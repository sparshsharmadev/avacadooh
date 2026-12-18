//! Experimental desktop control tools.
//!
//! The feature is disabled by default. When enabled, the agent gets tools for
//! screenshots, mouse movement/clicks, typing, key presses, and scrolling. Every
//! tool requires the normal permission prompt. A server-side kill switch can
//! disable the tools between calls.
//!
//! We shell out to small, well-known tools instead of linking desktop libraries:
//! - Linux: `grim` / `gnome-screenshot` / `spectacle` / ImageMagick `import`
//!   for screenshots, and `ydotool` / `xdotool` for input.
//! - Windows: PowerShell with .NET `System.Drawing` and `SendKeys`.
//!
//! Wayland (Fedora's default) restricts screen capture and input injection.
//! `ydotool` needs its daemon and `/dev/uinput` access; GNOME may block
//! virtual-keyboard tools. The app reports clear errors instead of pretending
//! an action worked. See `ARCHITECTURE.md` for the current support matrix.

use std::env;
use std::path::PathBuf;
use std::process::Output;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use tokio::process::Command;

use crate::agent::{Tool, ToolOutput};

/// Long enough for a portal/screenshot prompt, short enough to stay responsive.
const COMMAND_TIMEOUT_SECS: u64 = 15;
const MAX_SCREENSHOT_BYTES: usize = 8 * 1024 * 1024;
const MAX_TEXT_CHARS: usize = 2_000;
const MAX_KEYS_CHARS: usize = 64;
const MAX_SCROLL_STEPS: i64 = 20;

/// Shared on/off switch. The UI kill switch flips this immediately.
#[derive(Debug)]
pub struct ComputerUse {
    enabled: AtomicBool,
}

impl ComputerUse {
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled: AtomicBool::new(enabled),
        }
    }

    pub fn enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Relaxed);
    }

    fn ensure_enabled(&self) -> Result<(), String> {
        if self.enabled() {
            Ok(())
        } else {
            Err("Computer use is disabled. Turn it on in Settings and approve the action.".to_string())
        }
    }
}

/// Build the six experimental tools. The caller only adds these when the flag
/// is on and the selected model can accept images.
pub fn tools(control: Arc<ComputerUse>) -> Vec<Box<dyn Tool>> {
    vec![
        Box::new(ScreenshotTool {
            control: Arc::clone(&control),
        }),
        Box::new(MouseMoveTool {
            control: Arc::clone(&control),
        }),
        Box::new(MouseClickTool {
            control: Arc::clone(&control),
        }),
        Box::new(TypeTextTool {
            control: Arc::clone(&control),
        }),
        Box::new(KeyPressTool {
            control: Arc::clone(&control),
        }),
        Box::new(ScrollTool { control }),
    ]
}

struct ScreenshotTool {
    control: Arc<ComputerUse>,
}

#[async_trait]
impl Tool for ScreenshotTool {
    fn name(&self) -> &'static str {
        "screenshot"
    }

    fn description(&self) -> &'static str {
        "Capture the current screen and attach the PNG to the next model turn. Requires a vision-capable model and user approval."
    }

    fn requires_permission(&self) -> bool {
        true
    }

    fn parameters(&self) -> Value {
        json!({ "type": "object", "properties": {} })
    }

    async fn execute(&self, arguments: Value) -> Result<String, String> {
        Ok(self.execute_with_images(arguments).await?.text)
    }

    async fn execute_with_images(&self, _arguments: Value) -> Result<ToolOutput, String> {
        self.control.ensure_enabled()?;
        let (bytes, width, height) = capture_screen().await?;
        let size = bytes.len();
        let image = STANDARD.encode(&bytes);
        Ok(ToolOutput {
            text: format!(
                "Captured the screen as a {width}x{height} PNG ({:.1} MB). The image is attached to the next model turn; mouse coordinates match these pixels.",
                size as f64 / 1_048_576.0
            ),
            images: vec![image],
        })
    }
}

struct MouseMoveTool {
    control: Arc<ComputerUse>,
}

#[async_trait]
impl Tool for MouseMoveTool {
    fn name(&self) -> &'static str {
        "mouse_move"
    }

    fn description(&self) -> &'static str {
        "Move the mouse pointer to absolute screen coordinates. Coordinates use the same pixel space as the screenshot."
    }

    fn requires_permission(&self) -> bool {
        true
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "x": { "type": "integer", "description": "Horizontal pixel coordinate." },
                "y": { "type": "integer", "description": "Vertical pixel coordinate." }
            },
            "required": ["x", "y"]
        })
    }

    async fn execute(&self, arguments: Value) -> Result<String, String> {
        self.control.ensure_enabled()?;
        let x = required_i64(&arguments, "x")?;
        let y = required_i64(&arguments, "y")?;
        check_coordinates(x, y)?;
        move_mouse(x, y).await?;
        Ok(format!("Moved the mouse to ({x}, {y})."))
    }
}

struct MouseClickTool {
    control: Arc<ComputerUse>,
}

#[async_trait]
impl Tool for MouseClickTool {
    fn name(&self) -> &'static str {
        "mouse_click"
    }

    fn description(&self) -> &'static str {
        "Click a mouse button at absolute screen coordinates. Supports left, right, and middle buttons."
    }

    fn requires_permission(&self) -> bool {
        true
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "x": { "type": "integer", "description": "Horizontal pixel coordinate." },
                "y": { "type": "integer", "description": "Vertical pixel coordinate." },
                "button": {
                    "type": "string",
                    "enum": ["left", "right", "middle"],
                    "description": "Mouse button. Defaults to left."
                },
                "count": {
                    "type": "integer",
                    "description": "Number of clicks, 1 to 3. Defaults to 1."
                }
            },
            "required": ["x", "y"]
        })
    }

    async fn execute(&self, arguments: Value) -> Result<String, String> {
        self.control.ensure_enabled()?;
        let x = required_i64(&arguments, "x")?;
        let y = required_i64(&arguments, "y")?;
        check_coordinates(x, y)?;
        let button = optional_string(&arguments, "button")?.unwrap_or_else(|| "left".to_string());
        let button = MouseButton::parse(&button)?;
        let count = optional_u64(&arguments, "count")?.unwrap_or(1);
        if !(1..=3).contains(&count) {
            return Err("count must be between 1 and 3.".to_string());
        }
        click_mouse(x, y, button, count).await?;
        Ok(format!(
            "Clicked {} {count} time(s) at ({x}, {y}).",
            button.as_str()
        ))
    }
}

struct TypeTextTool {
    control: Arc<ComputerUse>,
}

#[async_trait]
impl Tool for TypeTextTool {
    fn name(&self) -> &'static str {
        "type_text"
    }

    fn description(&self) -> &'static str {
        "Type text into the focused window. This does not press Enter."
    }

    fn requires_permission(&self) -> bool {
        true
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "text": { "type": "string", "description": "Text to type (maximum 2000 characters)." }
            },
            "required": ["text"]
        })
    }

    async fn execute(&self, arguments: Value) -> Result<String, String> {
        self.control.ensure_enabled()?;
        let text = required_string(&arguments, "text")?;
        if text.is_empty() {
            return Err("text must not be empty.".to_string());
        }
        if text.chars().count() > MAX_TEXT_CHARS {
            return Err(format!("text is too long (maximum {MAX_TEXT_CHARS} characters)."));
        }
        if text.contains('\0') {
            return Err("text contains a NUL byte.".to_string());
        }
        type_text(&text).await?;
        Ok(format!("Typed {} character(s).", text.chars().count()))
    }
}

struct KeyPressTool {
    control: Arc<ComputerUse>,
}

#[async_trait]
impl Tool for KeyPressTool {
    fn name(&self) -> &'static str {
        "key_press"
    }

    fn description(&self) -> &'static str {
        "Press a key or key combination, for example 'Enter', 'ctrl+l', or 'alt+F4'."
    }

    fn requires_permission(&self) -> bool {
        true
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "keys": { "type": "string", "description": "Key or combination such as 'Enter', 'ctrl+c', or 'alt+F4'." }
            },
            "required": ["keys"]
        })
    }

    async fn execute(&self, arguments: Value) -> Result<String, String> {
        self.control.ensure_enabled()?;
        let keys = required_string(&arguments, "keys")?;
        let keys = keys.trim();
        if keys.is_empty() || keys.chars().count() > MAX_KEYS_CHARS {
            return Err(format!(
                "keys must be 1 to {MAX_KEYS_CHARS} characters long."
            ));
        }
        press_keys(keys).await?;
        Ok(format!("Pressed {keys}."))
    }
}

struct ScrollTool {
    control: Arc<ComputerUse>,
}

#[async_trait]
impl Tool for ScrollTool {
    fn name(&self) -> &'static str {
        "scroll"
    }

    fn description(&self) -> &'static str {
        "Scroll the mouse wheel. Positive amounts scroll down; negative amounts scroll up."
    }

    fn requires_permission(&self) -> bool {
        true
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "amount": {
                    "type": "integer",
                    "description": "Wheel steps from -20 to 20. Defaults to 3 (down)."
                }
            }
        })
    }

    async fn execute(&self, arguments: Value) -> Result<String, String> {
        self.control.ensure_enabled()?;
        let amount = optional_i64(&arguments, "amount")?.unwrap_or(3);
        if amount == 0 || amount.unsigned_abs() > MAX_SCROLL_STEPS as u64 {
            return Err(format!(
                "amount must be between -{MAX_SCROLL_STEPS} and {MAX_SCROLL_STEPS}, excluding 0."
            ));
        }
        scroll(amount).await?;
        Ok(format!("Scrolled {amount} step(s)."))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MouseButton {
    Left,
    Right,
    Middle,
}

impl MouseButton {
    fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "left" | "1" => Ok(Self::Left),
            "right" | "2" => Ok(Self::Right),
            "middle" | "3" => Ok(Self::Middle),
            _ => Err(format!(
                "Unknown mouse button '{raw}'. Use left, right, or middle."
            )),
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Middle => "middle",
        }
    }

    fn ydotool_code(self) -> &'static str {
        match self {
            Self::Left => "0xC0",
            Self::Right => "0xC1",
            Self::Middle => "0xC2",
        }
    }

    fn xdotool_code(self) -> &'static str {
        match self {
            Self::Left => "1",
            Self::Right => "3",
            Self::Middle => "2",
        }
    }
}

fn required_string(arguments: &Value, key: &str) -> Result<String, String> {
    let object = arguments
        .as_object()
        .ok_or_else(|| "Tool arguments must be a JSON object.".to_string())?;
    match object.get(key) {
        None | Some(Value::Null) => Err(format!("Missing required argument '{key}'.")),
        Some(Value::String(text)) => Ok(text.clone()),
        Some(_) => Err(format!("Argument '{key}' must be a string.")),
    }
}

fn optional_string(arguments: &Value, key: &str) -> Result<Option<String>, String> {
    let object = arguments
        .as_object()
        .ok_or_else(|| "Tool arguments must be a JSON object.".to_string())?;
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(format!("Argument '{key}' must be a string.")),
    }
}

fn required_i64(arguments: &Value, key: &str) -> Result<i64, String> {
    optional_i64(arguments, key)?.ok_or_else(|| format!("Missing required argument '{key}'."))
}

fn optional_i64(arguments: &Value, key: &str) -> Result<Option<i64>, String> {
    let object = arguments
        .as_object()
        .ok_or_else(|| "Tool arguments must be a JSON object.".to_string())?;
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_i64()
            .map(Some)
            .ok_or_else(|| format!("Argument '{key}' must be a whole number.")),
    }
}

fn optional_u64(arguments: &Value, key: &str) -> Result<Option<u64>, String> {
    let object = arguments
        .as_object()
        .ok_or_else(|| "Tool arguments must be a JSON object.".to_string())?;
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_u64()
            .map(Some)
            .ok_or_else(|| format!("Argument '{key}' must be a positive whole number.")),
    }
}

fn check_coordinates(x: i64, y: i64) -> Result<(), String> {
    if !(-100_000..=100_000).contains(&x) || !(-100_000..=100_000).contains(&y) {
        return Err("x and y must be between -100000 and 100000.".to_string());
    }
    Ok(())
}

async fn run_program(program: &str, args: &[String]) -> Result<Output, String> {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    {
        command.creation_flags(0x0800_0000);
    }

    match tokio::time::timeout(Duration::from_secs(COMMAND_TIMEOUT_SECS), command.output()).await {
        Ok(Ok(output)) => Ok(output),
        Ok(Err(err)) => Err(format!("Could not start {program}: {err}")),
        Err(_) => Err(format!(
            "{program} timed out after {COMMAND_TIMEOUT_SECS}s."
        )),
    }
}

async fn run_first(attempts: Vec<(&str, Vec<String>)>) -> Result<(), String> {
    let mut errors = Vec::new();
    let mut tried = Vec::new();
    for (program, args) in attempts {
        tried.push(program);
        match run_program(program, &args).await {
            Ok(output) if output.status.success() => return Ok(()),
            Ok(output) => {
                let stderr = String::from_utf8_lossy(&output.stderr);
                let stdout = String::from_utf8_lossy(&output.stdout);
                let detail = [stderr.trim(), stdout.trim()]
                    .into_iter()
                    .find(|text| !text.is_empty())
                    .unwrap_or("no error text");
                errors.push(format!("{program}: {detail}"));
            }
            Err(err) => errors.push(err),
        }
    }
    Err(format!(
        "No working desktop input backend. Tried {}. On Fedora Wayland install \
         ydotool (and start ydotoold) or use an X11 session; on Windows PowerShell is required. Details: {}",
        tried.join(", "),
        errors.join(" | ")
    ))
}

fn wayland_session() -> bool {
    env::var("WAYLAND_DISPLAY").is_ok()
        || env::var("XDG_SESSION_TYPE")
            .is_ok_and(|value| value.eq_ignore_ascii_case("wayland"))
}

fn now_nanos() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0)
}

fn screenshot_path() -> PathBuf {
    env::temp_dir().join(format!(
        "avacadooh-screenshot-{}-{}.png",
        std::process::id(),
        now_nanos()
    ))
}

async fn capture_screen() -> Result<(Vec<u8>, u32, u32), String> {
    let path = screenshot_path();
    let path_text = path.to_string_lossy().to_string();
    let attempts = screenshot_attempts(&path_text);
    let mut errors = Vec::new();
    for (program, args) in attempts {
        let _ = std::fs::remove_file(&path);
        match run_program(program, &args).await {
            Ok(output) if output.status.success() => {
                if let Ok(bytes) = std::fs::read(&path) {
                    let _ = std::fs::remove_file(&path);
                    if bytes.len() > MAX_SCREENSHOT_BYTES {
                        return Err(format!(
                            "Screenshot is too large ({} bytes; maximum {}).",
                            bytes.len(),
                            MAX_SCREENSHOT_BYTES
                        ));
                    }
                    let (width, height) = png_size(&bytes)
                        .ok_or_else(|| format!("{program} did not produce a PNG image."))?;
                    return Ok((bytes, width, height));
                }
                errors.push(format!("{program}: wrote no screenshot file"));
            }
            Ok(output) => {
                let stderr = String::from_utf8_lossy(&output.stderr);
                errors.push(format!("{program}: {stderr}"));
            }
            Err(err) => errors.push(err),
        }
    }
    let _ = std::fs::remove_file(&path);
    Err(format!(
        "Could not capture the screen. On Fedora Wayland install grim (GNOME may ask for screen-share permission) or use an X11 session. Tried: {}",
        errors.join(" | ")
    ))
}

fn screenshot_attempts(path: &str) -> Vec<(&'static str, Vec<String>)> {
    #[cfg(target_os = "windows")]
    {
        let script = format!(
            "Add-Type -AssemblyName System.Windows.Forms; Add-Type -AssemblyName System.Drawing; \
             $b=[System.Windows.Forms.SystemInformation]::VirtualScreen; \
             $bmp=New-Object System.Drawing.Bitmap $b.Width,$b.Height; \
             $g=[System.Drawing.Graphics]::FromImage($bmp); \
             $g.CopyFromScreen($b.Left,$b.Top,0,0,$bmp.Size); \
             $bmp.Save('{}',[System.Drawing.Imaging.ImageFormat]::Png); \
             $g.Dispose(); $bmp.Dispose()",
            path.replace('\'', "''")
        );
        vec![("powershell.exe", vec![
            "-NoProfile".to_string(),
            "-NonInteractive".to_string(),
            "-Command".to_string(),
            script,
        ])]
    }
    #[cfg(target_os = "linux")]
    {
        let mut attempts = Vec::new();
        let grim = ("grim", vec!["-t".to_string(), "png".to_string(), path.to_string()]);
        let import = (
            "import",
            vec!["-window".to_string(), "root".to_string(), path.to_string()],
        );
        let gnome = (
            "gnome-screenshot",
            vec!["-f".to_string(), path.to_string()],
        );
        let spectacle = (
            "spectacle",
            vec![
                "-b".to_string(),
                "-n".to_string(),
                "-o".to_string(),
                path.to_string(),
            ],
        );
        if wayland_session() {
            attempts.extend([grim, gnome, spectacle, import]);
        } else {
            attempts.extend([import, gnome, grim, spectacle]);
        }
        attempts
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        vec![(
            "screencapture",
            vec!["-x".to_string(), path.to_string()],
        )]
    }
}

fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
    if bytes.len() < 24 || &bytes[..8] != PNG_SIGNATURE || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
    let height = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
    Some((width, height))
}

async fn move_mouse(x: i64, y: i64) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        let x = x.to_string();
        let y = y.to_string();
        let ydotool = (
            "ydotool",
            vec!["mousemove".to_string(), "--absolute".to_string(), x.clone(), y.clone()],
        );
        let xdotool = (
            "xdotool",
            vec!["mousemove".to_string(), x, y],
        );
        return if wayland_session() {
            run_first(vec![ydotool, xdotool]).await
        } else {
            run_first(vec![xdotool, ydotool]).await
        };
    }
    #[cfg(target_os = "windows")]
    {
        let script = format!(
            "Add-Type -AssemblyName System.Windows.Forms; \
             [System.Windows.Forms.Cursor]::Position = New-Object System.Drawing.Point({x},{y})"
        );
        return powershell(&script).await;
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        let x = x.to_string();
        let y = y.to_string();
        run_first(vec![(
            "cliclick",
            vec![format!("m:{x},{y}")],
        )])
        .await
    }
}

async fn click_mouse(
    x: i64,
    y: i64,
    button: MouseButton,
    count: u64,
) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        let x = x.to_string();
        let y = y.to_string();
        let count = count.to_string();
        let ydotool_move = (
            "ydotool",
            vec!["mousemove".to_string(), "--absolute".to_string(), x.clone(), y.clone()],
        );
        let ydotool_click = (
            "ydotool",
            vec![
                "click".to_string(),
                "--repeat".to_string(),
                count.clone(),
                button.ydotool_code().to_string(),
            ],
        );
        let xdotool_move = (
            "xdotool",
            vec!["mousemove".to_string(), x, y],
        );
        let xdotool_click = (
            "xdotool",
            vec![
                "click".to_string(),
                "--repeat".to_string(),
                count,
                button.xdotool_code().to_string(),
            ],
        );
        // Move and click are separate commands so each can fall back cleanly.
        if wayland_session() {
            run_first(vec![ydotool_move, xdotool_move]).await?;
            run_first(vec![ydotool_click, xdotool_click]).await
        } else {
            run_first(vec![xdotool_move, ydotool_move]).await?;
            run_first(vec![xdotool_click, ydotool_click]).await
        }
    }
    #[cfg(target_os = "windows")]
    {
        let down = match button {
            MouseButton::Left => 0x0002,
            MouseButton::Right => 0x0008,
            MouseButton::Middle => 0x0020,
        };
        let up = match button {
            MouseButton::Left => 0x0004,
            MouseButton::Right => 0x0010,
            MouseButton::Middle => 0x0040,
        };
        let script = format!(
            "Add-Type -AssemblyName System.Windows.Forms; \
             Add-Type @'\nusing System;\nusing System.Runtime.InteropServices;\n\
             public class AvacadoohMouse {{ \
             [DllImport(\"user32.dll\")] public static extern bool SetCursorPos(int x, int y); \
             [DllImport(\"user32.dll\")] public static extern void mouse_event(uint f, uint x, uint y, uint d, UIntPtr e); }}'@; \
             [AvacadoohMouse]::SetCursorPos({x},{y}); \
             1..{count} | ForEach-Object {{ \
               [AvacadoohMouse]::mouse_event(0x{down:04X},0,0,0,[UIntPtr]::Zero); \
               [AvacadoohMouse]::mouse_event(0x{up:04X},0,0,0,[UIntPtr]::Zero) }}"
        );
        return powershell(&script).await;
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        let x = x.to_string();
        let y = y.to_string();
        let button = button.as_str().to_string();
        run_first(vec![(
            "cliclick",
            (0..count).map(|_| format!("c:{x},{y}")).collect(),
        )])
        .await
    }
}

async fn type_text(text: &str) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        let ydotool = (
            "ydotool",
            vec!["type".to_string(), "--".to_string(), text.to_string()],
        );
        let xdotool = (
            "xdotool",
            vec![
                "type".to_string(),
                "--clearmodifiers".to_string(),
                "--".to_string(),
                text.to_string(),
            ],
        );
        let wtype = ("wtype", vec![text.to_string()]);
        return if wayland_session() {
            run_first(vec![ydotool, wtype, xdotool]).await
        } else {
            run_first(vec![xdotool, ydotool, wtype]).await
        };
    }
    #[cfg(target_os = "windows")]
    {
        let script = format!(
            "Add-Type -AssemblyName System.Windows.Forms; [System.Windows.Forms.SendKeys]::SendWait('{}')",
            escape_sendkeys_text(text)
        );
        return powershell(&script).await;
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        return run_first(vec![("cliclick", vec![format!("t:{text}")])]).await;
    }
}

async fn press_keys(keys: &str) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        let xdotool = (
            "xdotool",
            vec![
                "key".to_string(),
                "--clearmodifiers".to_string(),
                normalize_xdotool_keys(keys),
            ],
        );
        let ydotool = ydotool_key_sequence(keys).map(|sequence| {
            let mut args = vec!["key".to_string()];
            args.extend(sequence);
            ("ydotool", args)
        });
        let wtype = if keys.contains('+') {
            None
        } else {
            Some((
                "wtype",
                vec!["-k".to_string(), normalize_wtype_key(keys)],
            ))
        };
        let mut attempts = Vec::new();
        if wayland_session() {
            if let Some(ydotool) = ydotool {
                attempts.push(ydotool);
            }
            if let Some(wtype) = wtype {
                attempts.push(wtype);
            }
            attempts.push(xdotool);
        } else {
            attempts.push(xdotool);
            if let Some(ydotool) = ydotool {
                attempts.push(ydotool);
            }
        }
        return run_first(attempts).await;
    }
    #[cfg(target_os = "windows")]
    {
        let sendkeys = windows_sendkeys(keys)?;
        let script = format!(
            "Add-Type -AssemblyName System.Windows.Forms; [System.Windows.Forms.SendKeys]::SendWait('{sendkeys}')"
        );
        return powershell(&script).await;
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        return run_first(vec![("cliclick", vec![format!("kp:{keys}")])]).await;
    }
}

async fn scroll(amount: i64) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        let amount_text = amount.to_string();
        let ydotool = (
            "ydotool",
            vec![
                "mousemove".to_string(),
                "--wheel".to_string(),
                "-y".to_string(),
                amount_text.clone(),
            ],
        );
        let button = if amount > 0 { "5" } else { "4" };
        let xdotool = (
            "xdotool",
            vec![
                "click".to_string(),
                "--repeat".to_string(),
                amount.unsigned_abs().to_string(),
                button.to_string(),
            ],
        );
        return if wayland_session() {
            run_first(vec![ydotool, xdotool]).await
        } else {
            run_first(vec![xdotool, ydotool]).await
        };
    }
    #[cfg(target_os = "windows")]
    {
        let delta = -120 * amount;
        let script = format!(
            "Add-Type @'\nusing System;\nusing System.Runtime.InteropServices;\n\
             public class AvacadoohWheel {{ \
             [DllImport(\"user32.dll\")] public static extern void mouse_event(uint f, uint x, uint y, int d, UIntPtr e); }}'@; \
             [AvacadoohWheel]::mouse_event(0x0800,0,0,{delta},[UIntPtr]::Zero)"
        );
        return powershell(&script).await;
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        let direction = if amount > 0 { "d" } else { "u" };
        let mut args = Vec::new();
        for _ in 0..amount.unsigned_abs() {
            args.push(format!("w:{direction}"));
        }
        return run_first(vec![("cliclick", args)]).await;
    }
}

#[cfg(target_os = "windows")]
async fn powershell(script: &str) -> Result<(), String> {
    let args = vec![
        "-NoProfile".to_string(),
        "-NonInteractive".to_string(),
        "-STA".to_string(),
        "-Command".to_string(),
        script.to_string(),
    ];
    match run_program("powershell.exe", &args).await? {
        output if output.status.success() => Ok(()),
        output => {
            let stderr = String::from_utf8_lossy(&output.stderr);
            Err(format!("PowerShell failed: {stderr}"))
        }
    }
}

#[cfg(target_os = "linux")]
fn ydotool_key_sequence(keys: &str) -> Option<Vec<String>> {
    let parts: Vec<&str> = keys.split('+').map(str::trim).filter(|s| !s.is_empty()).collect();
    if parts.is_empty() {
        return None;
    }
    let mut codes = Vec::new();
    for part in &parts {
        codes.push(key_to_linux_code(part)?);
    }
    let mut sequence = Vec::new();
    for code in &codes {
        sequence.push(format!("{code}:1"));
    }
    for code in codes.iter().rev() {
        sequence.push(format!("{code}:0"));
    }
    Some(sequence)
}

#[cfg(any(target_os = "linux", test))]
fn key_to_linux_code(key: &str) -> Option<u16> {
    const LETTERS: [u16; 26] = [
        30, 48, 46, 32, 18, 33, 34, 35, 23, 36, 37, 38, 50, 49, 24, 25, 16, 19, 31, 20, 22, 47,
        17, 45, 21, 44,
    ];
    let lower = key.trim().to_ascii_lowercase();
    if lower.len() == 1 {
        let ch = lower.chars().next()?;
        if ch.is_ascii_alphabetic() {
            return Some(LETTERS[(ch as u8 - b'a') as usize]);
        }
        if ch.is_ascii_digit() {
            return Some(if ch == '0' { 11 } else { (ch as u16) - ('1' as u16) + 2 });
        }
        return match ch {
            '-' => Some(12),
            '=' => Some(13),
            '[' => Some(26),
            ']' => Some(27),
            '\\' => Some(43),
            ';' => Some(39),
            '\'' => Some(40),
            '`' => Some(41),
            ',' => Some(51),
            '.' => Some(52),
            '/' => Some(53),
            ' ' => Some(57),
            _ => None,
        };
    }
    match lower.as_str() {
        "ctrl" | "control" => Some(29),
        "shift" => Some(42),
        "alt" | "option" => Some(56),
        "super" | "meta" | "win" | "windows" => Some(125),
        "enter" | "return" => Some(28),
        "tab" => Some(15),
        "esc" | "escape" => Some(1),
        "backspace" | "back" => Some(14),
        "delete" | "del" => Some(111),
        "insert" | "ins" => Some(110),
        "home" => Some(102),
        "end" => Some(107),
        "pageup" | "page_up" | "prior" => Some(104),
        "pagedown" | "page_down" | "next" => Some(109),
        "up" | "arrowup" => Some(103),
        "down" | "arrowdown" => Some(108),
        "left" | "arrowleft" => Some(105),
        "right" | "arrowright" => Some(106),
        "space" | "spacebar" => Some(57),
        "f1" => Some(59),
        "f2" => Some(60),
        "f3" => Some(61),
        "f4" => Some(62),
        "f5" => Some(63),
        "f6" => Some(64),
        "f7" => Some(65),
        "f8" => Some(66),
        "f9" => Some(67),
        "f10" => Some(68),
        "f11" => Some(87),
        "f12" => Some(88),
        _ => lower.parse::<u16>().ok(),
    }
}

#[cfg(target_os = "linux")]
fn normalize_xdotool_keys(keys: &str) -> String {
    keys.split('+')
        .map(|part| {
            let lower = part.trim().to_ascii_lowercase();
            match lower.as_str() {
                "enter" | "return" => "Return".to_string(),
                "esc" | "escape" => "Escape".to_string(),
                "backspace" | "back" => "BackSpace".to_string(),
                "delete" | "del" => "Delete".to_string(),
                "insert" | "ins" => "Insert".to_string(),
                "pageup" | "page_up" => "Page_Up".to_string(),
                "pagedown" | "page_down" => "Page_Down".to_string(),
                "up" => "Up".to_string(),
                "down" => "Down".to_string(),
                "left" => "Left".to_string(),
                "right" => "Right".to_string(),
                "space" | "spacebar" => "space".to_string(),
                "super" | "meta" | "win" | "windows" => "super".to_string(),
                _ => part.trim().to_string(),
            }
        })
        .collect::<Vec<_>>()
        .join("+")
}

#[cfg(target_os = "linux")]
fn normalize_wtype_key(key: &str) -> String {
    match key.trim().to_ascii_lowercase().as_str() {
        "enter" | "return" => "Return".to_string(),
        "esc" | "escape" => "Escape".to_string(),
        "tab" => "Tab".to_string(),
        "space" | "spacebar" => "space".to_string(),
        "backspace" => "BackSpace".to_string(),
        "delete" | "del" => "Delete".to_string(),
        "up" => "Up".to_string(),
        "down" => "Down".to_string(),
        "left" => "Left".to_string(),
        "right" => "Right".to_string(),
        other => other.to_string(),
    }
}

#[cfg(any(target_os = "windows", test))]
fn windows_sendkeys(keys: &str) -> Result<String, String> {
    let parts: Vec<String> = keys
        .split('+')
        .map(|part| part.trim().to_ascii_lowercase())
        .filter(|part| !part.is_empty())
        .collect();
    if parts.is_empty() {
        return Err("keys must not be empty.".to_string());
    }
    let mut prefix = String::new();
    let mut key = None;
    for part in parts {
        match part.as_str() {
            "ctrl" | "control" => prefix.push('^'),
            "alt" => prefix.push('%'),
            "shift" => prefix.push('+'),
            "super" | "meta" | "win" | "windows" => {
                return Err("The Windows key is not supported by key_press yet.".to_string());
            }
            _ => {
                if key.is_some() {
                    return Err("Use one key plus modifiers, for example ctrl+l.".to_string());
                }
                key = Some(part);
            }
        }
    }
    let key = key.ok_or_else(|| "Missing a key after the modifiers.".to_string())?;
    let rendered = match key.as_str() {
        "enter" | "return" => "{ENTER}".to_string(),
        "tab" => "{TAB}".to_string(),
        "esc" | "escape" => "{ESC}".to_string(),
        "backspace" | "back" => "{BACKSPACE}".to_string(),
        "delete" | "del" => "{DELETE}".to_string(),
        "insert" | "ins" => "{INSERT}".to_string(),
        "home" => "{HOME}".to_string(),
        "end" => "{END}".to_string(),
        "pageup" | "page_up" => "{PGUP}".to_string(),
        "pagedown" | "page_down" => "{PGDN}".to_string(),
        "up" => "{UP}".to_string(),
        "down" => "{DOWN}".to_string(),
        "left" => "{LEFT}".to_string(),
        "right" => "{RIGHT}".to_string(),
        "space" | "spacebar" => " ".to_string(),
        "f1" | "f2" | "f3" | "f4" | "f5" | "f6" | "f7" | "f8" | "f9" | "f10" | "f11" | "f12" => {
            format!("{{{}}}", key.to_ascii_uppercase())
        }
        single if single.chars().count() == 1 => single.to_string(),
        _ => return Err(format!("Unknown Windows key '{key}'.")),
    };
    Ok(format!("{prefix}{rendered}"))
}

#[cfg(any(target_os = "windows", test))]
fn escape_sendkeys_text(text: &str) -> String {
    let mut escaped = String::new();
    for ch in text.chars() {
        match ch {
            '+' | '^' | '%' | '~' | '(' | ')' | '{' | '}' | '[' | ']' => {
                escaped.push('{');
                escaped.push(ch);
                escaped.push('}');
            }
            '\n' => escaped.push_str("{ENTER}"),
            '\r' => {}
            '\t' => escaped.push_str("{TAB}"),
            other => escaped.push(other),
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn all_tools_require_permission_and_respect_the_kill_switch() {
        let control = Arc::new(ComputerUse::new(false));
        let tools = tools(control);
        assert_eq!(tools.len(), 6);
        for tool in &tools {
            assert!(tool.requires_permission(), "{} must require permission", tool.name());
            let error = tool.execute(json!({})).await.unwrap_err();
            assert!(error.contains("Computer use is disabled"));
        }
    }

    #[test]
    fn reads_png_dimensions() {
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        bytes.extend_from_slice(&1920u32.to_be_bytes());
        bytes.extend_from_slice(&1080u32.to_be_bytes());
        bytes.extend_from_slice(&[8, 6, 0, 0, 0]);
        assert_eq!(png_size(&bytes), Some((1920, 1080)));
        assert_eq!(png_size(b"not a png"), None);
    }

    #[test]
    fn maps_key_names() {
        assert_eq!(key_to_linux_code("a"), Some(30));
        assert_eq!(key_to_linux_code("0"), Some(11));
        assert_eq!(key_to_linux_code("ctrl"), Some(29));
        assert_eq!(key_to_linux_code("f12"), Some(88));
        assert_eq!(key_to_linux_code("nope"), None);

        #[cfg(target_os = "linux")]
        {
            let sequence = ydotool_key_sequence("ctrl+l").unwrap();
            assert_eq!(sequence, vec!["29:1", "38:1", "38:0", "29:0"]);
            assert_eq!(normalize_xdotool_keys("enter"), "Return");
        }
    }

    #[test]
    fn parses_mouse_buttons() {
        assert_eq!(MouseButton::parse("left").unwrap(), MouseButton::Left);
        assert_eq!(MouseButton::parse("RIGHT").unwrap(), MouseButton::Right);
        assert_eq!(MouseButton::parse("3").unwrap(), MouseButton::Middle);
        assert!(MouseButton::parse("thumb").is_err());
    }

    #[test]
    fn escapes_windows_text_and_shortcuts() {
        assert_eq!(escape_sendkeys_text("a+b{c}\n"), "a{+}b{{}c{}}{ENTER}");
        assert_eq!(windows_sendkeys("ctrl+l").unwrap(), "^l");
        assert_eq!(windows_sendkeys("alt+F4").unwrap(), "%{F4}");
        assert!(windows_sendkeys("ctrl+alt").is_err());
    }
}
