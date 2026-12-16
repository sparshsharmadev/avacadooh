//! Terminal tool for the agent.
//!
//! Runs one non-interactive shell command inside the selected workspace. It
//! always uses the workspace root (or a subfolder the model names) as the
//! working directory, closes stdin, disables pagers/colors, enforces a timeout,
//! and caps how much output is kept. Later phases add a permission prompt; for
//! now selecting a workspace is what enables commands.

use std::path::PathBuf;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;

use crate::agent::Tool;
use crate::workspace;

const DEFAULT_TIMEOUT_SECS: u64 = 30;
const MAX_TIMEOUT_SECS: u64 = 120;
/// Bytes read from each stream before the rest is drained and discarded.
const MAX_CAPTURE_BYTES: usize = 64 * 1024;
/// Total output characters returned to the model.
const MAX_OUTPUT_CHARS: usize = 12_000;

/// Build the command tool for a canonical workspace root.
pub fn tool(root: PathBuf) -> Box<dyn Tool> {
    Box::new(RunCommandTool { root })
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

struct RunCommandTool {
    root: PathBuf,
}

#[async_trait]
impl Tool for RunCommandTool {
    fn name(&self) -> &'static str {
        "run_command"
    }

    fn description(&self) -> &'static str {
        "Run a non-interactive shell command in the workspace and return its exit code, stdout, and stderr. stdin is closed, so do not run interactive programs. Default timeout is 30 seconds (maximum 120)."
    }

    fn requires_permission(&self) -> bool {
        true
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "command": {
                    "type": "string",
                    "description": "Shell command to run, for example 'cargo test' or 'git status'."
                },
                "cwd": {
                    "type": "string",
                    "description": "Working directory relative to the workspace root. Defaults to the root."
                },
                "timeout_secs": {
                    "type": "integer",
                    "description": "Timeout in seconds. Defaults to 30, maximum 120."
                }
            },
            "required": ["command"]
        })
    }

    async fn execute(&self, arguments: Value) -> Result<String, String> {
        let command_text = required_string(&arguments, "command")?;
        if command_text.trim().is_empty() {
            return Err("command must not be empty.".to_string());
        }
        let requested_cwd = optional_string(&arguments, "cwd")?.unwrap_or_else(|| ".".to_string());
        let cwd = workspace::resolve(&self.root, &requested_cwd)?;
        let metadata = std::fs::metadata(&cwd)
            .map_err(|err| format!("Cannot open working directory '{requested_cwd}': {err}"))?;
        if !metadata.is_dir() {
            return Err(format!("Working directory '{requested_cwd}' is not a folder."));
        }

        let requested_timeout = optional_u64(&arguments, "timeout_secs")?
            .unwrap_or(DEFAULT_TIMEOUT_SECS);
        if requested_timeout == 0 {
            return Err("timeout_secs must be at least 1.".to_string());
        }
        let timeout_secs = requested_timeout.min(MAX_TIMEOUT_SECS);

        let mut command = build_shell_command(&command_text);
        command
            .current_dir(&cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .env("NO_COLOR", "1")
            .env("CLICOLOR", "0")
            .env("PAGER", "cat")
            .env("GIT_PAGER", "cat")
            .env("GIT_TERMINAL_PROMPT", "0");
        #[cfg(windows)]
        {
            // Avoid flashing a console window when the desktop build spawns commands.
            command.creation_flags(0x0800_0000);
        }

        let mut child = command
            .spawn()
            .map_err(|err| format!("Could not start command: {err}"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "Could not capture command stdout.".to_string())?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| "Could not capture command stderr.".to_string())?;

        // Readers write into shared buffers as chunks arrive, so a timeout still
        // has whatever the command printed before it was killed.
        let stdout_state = Arc::new(Mutex::new(StreamCapture::default()));
        let stderr_state = Arc::new(Mutex::new(StreamCapture::default()));
        let run = async {
            tokio::join!(
                read_limited(stdout, MAX_CAPTURE_BYTES, Arc::clone(&stdout_state)),
                read_limited(stderr, MAX_CAPTURE_BYTES, Arc::clone(&stderr_state)),
                child.wait(),
            )
        };

        let outcome = tokio::time::timeout(Duration::from_secs(timeout_secs), run).await;
        let timed_out = outcome.is_err();
        let exit_code = match outcome {
            Ok(((), (), status)) => {
                let status = status.map_err(|err| format!("Command wait failed: {err}"))?;
                status
                    .code()
                    .map(|code| code.to_string())
                    .unwrap_or_else(|| "none (terminated by signal)".to_string())
            }
            Err(_) => {
                // The wait future was dropped, so kill the direct child. Shell
                // subprocesses it started may outlive it; see ARCHITECTURE.md.
                let _ = child.kill().await;
                "killed".to_string()
            }
        };

        let (stdout, stdout_cut) = take_stream(&stdout_state);
        let (stderr, stderr_cut) = take_stream(&stderr_state);
        let mut stdout = stdout;
        let mut stderr = stderr;
        if stdout_cut {
            stdout.push_str("\n[stdout truncated]");
        }
        if stderr_cut {
            stderr.push_str("\n[stderr truncated]");
        }

        let mut output = String::new();
        if timed_out {
            output.push_str(&format!(
                "timed_out: true (limit {timeout_secs}s)\nexit_code: {exit_code}\n"
            ));
        } else {
            output.push_str(&format!("exit_code: {exit_code}\n"));
        }
        push_section(&mut output, "stdout", &stdout);
        push_section(&mut output, "stderr", &stderr);

        let (output, truncated) = truncate_chars(output, MAX_OUTPUT_CHARS);
        if truncated {
            return Ok(format!("{output}\n[output truncated]"));
        }
        Ok(output)
    }
}

fn build_shell_command(command: &str) -> Command {
    #[cfg(windows)]
    {
        let mut shell = Command::new("cmd");
        shell.args(["/C", command]);
        shell
    }
    #[cfg(not(windows))]
    {
        let mut shell = Command::new("sh");
        shell.args(["-c", command]);
        shell
    }
}

#[derive(Default)]
struct StreamCapture {
    bytes: Vec<u8>,
    truncated: bool,
}

fn take_stream(state: &Mutex<StreamCapture>) -> (String, bool) {
    let state = state.lock().unwrap();
    (
        String::from_utf8_lossy(&state.bytes).into_owned(),
        state.truncated,
    )
}

/// Keep reading until EOF so the child never blocks on a full pipe, but only
/// remember the first `max_bytes` bytes.
async fn read_limited<R: AsyncRead + Unpin>(
    mut reader: R,
    max_bytes: usize,
    capture: Arc<Mutex<StreamCapture>>,
) {
    let mut buffer = [0u8; 8192];
    loop {
        match reader.read(&mut buffer).await {
            Ok(0) => break,
            Ok(read) => {
                let mut state = capture.lock().unwrap();
                if state.bytes.len() >= max_bytes {
                    state.truncated = true;
                    continue;
                }
                let take = read.min(max_bytes - state.bytes.len());
                state.bytes.extend_from_slice(&buffer[..take]);
                if take < read {
                    state.truncated = true;
                }
            }
            Err(_) => break,
        }
    }
}

fn push_section(output: &mut String, label: &str, text: &str) {
    output.push_str(label);
    output.push_str(":\n");
    if text.is_empty() {
        output.push_str("(empty)\n");
    } else {
        output.push_str(text);
        if !text.ends_with('\n') {
            output.push('\n');
        }
    }
}

fn truncate_chars(text: String, max_chars: usize) -> (String, bool) {
    if text.chars().count() <= max_chars {
        return (text, false);
    }
    (text.chars().take(max_chars).collect(), true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = workspace::canonical_root(dir.path().to_str().unwrap()).unwrap();
        (dir, root)
    }

    #[tokio::test]
    async fn runs_command_in_the_workspace_root() {
        let (_dir, root) = setup();
        let command = tool(root);
        let output = command
            .execute(json!({ "command": "echo hello terminal" }))
            .await
            .unwrap();
        assert!(output.contains("exit_code: 0"));
        assert!(output.contains("hello terminal"));
    }

    #[tokio::test]
    async fn reports_nonzero_exit_and_stderr() {
        let dir = tempfile::tempdir().unwrap();
        let root = workspace::canonical_root(dir.path().to_str().unwrap()).unwrap();
        let command = tool(root);
        let output = command
            .execute(json!({ "command": "echo oops 1>&2 && exit 3" }))
            .await
            .unwrap();
        assert!(output.contains("exit_code: 3"));
        assert!(output.contains("stderr:"));
        assert!(output.contains("oops"));
    }

    #[tokio::test]
    async fn supports_a_workspace_relative_cwd() {
        let (_dir, root) = setup();
        std::fs::create_dir(root.join("sub")).unwrap();
        let command = tool(root);

        #[cfg(unix)]
        let (cmd, expected) = ("pwd", "sub");
        #[cfg(windows)]
        let (cmd, expected) = ("cd", "sub");

        let output = command
            .execute(json!({ "command": cmd, "cwd": "sub" }))
            .await
            .unwrap();
        assert!(output.contains("exit_code: 0"));
        // The printed path ends with the subfolder name.
        let stdout_line = output
            .lines()
            .find(|line| line.ends_with(expected))
            .expect("command should print the cwd");
        assert!(stdout_line.replace('\\', "/").ends_with(expected));

        let escaped = command
            .execute(json!({ "command": cmd, "cwd": "../" }))
            .await;
        assert!(escaped.is_err());
    }

    #[tokio::test]
    async fn times_out_long_commands() {
        let (_dir, root) = setup();
        let command = tool(root);

        #[cfg(unix)]
        let shell = "echo before-timeout; sleep 5";
        #[cfg(windows)]
        let shell = "echo before-timeout & ping -n 6 127.0.0.1 >NUL";

        let output = command
            .execute(json!({ "command": shell, "timeout_secs": 1 }))
            .await
            .unwrap();
        assert!(output.contains("timed_out: true"));
        assert!(output.contains("limit 1s"));
        assert!(output.contains("before-timeout"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn truncates_large_output() {
        let (_dir, root) = setup();
        let command = tool(root);
        let output = command
            .execute(json!({ "command": "seq 1 20000" }))
            .await
            .unwrap();
        assert!(output.contains("[output truncated]"));
        assert!(output.chars().count() < MAX_OUTPUT_CHARS + 100);
    }

    #[tokio::test]
    async fn rejects_empty_commands_and_bad_arguments() {
        let (_dir, root) = setup();
        let command = tool(root);
        assert!(command.execute(json!({ "command": "  " })).await.is_err());
        assert!(command.execute(json!({ "command": 5 })).await.is_err());
        assert!(
            command
                .execute(json!({ "command": "echo hi", "timeout_secs": 0 }))
                .await
                .is_err()
        );
    }
}
