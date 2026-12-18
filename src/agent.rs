//! Agent loop: lets a local model call tools and see their results.
//!
//! Unlike `/api/chat` (a transparent proxy), the agent talks to Ollama itself.
//! It needs structured `tool_calls` from the model, and it must append the
//! tool results to the conversation before asking the model to continue.
//!
//! Events are written to an mpsc channel as newline-delimited JSON. The HTTP
//! handler turns that channel into a streaming response.

use std::convert::Infallible;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::context::{self, ProjectInstructions};
use crate::permissions::{PermissionBroker, PermissionMode, REQUEST_TIMEOUT_SECS};

pub const DEFAULT_MAX_STEPS: u32 = 8;
pub const MAX_ALLOWED_STEPS: u32 = 16;

/// Hard stop for runaway model text so history cannot grow forever.
const MAX_MODEL_TEXT_BYTES: usize = 1_000_000;

/// Keep only the newest screenshots in a turn. Older screenshots are no longer
/// useful and would otherwise crowd out conversation context.
const MAX_SCREENSHOT_IMAGES: usize = 2;

/// Kept short on purpose; the full agent prompt lands in a later phase.
const AGENT_SYSTEM_PROMPT: &str = "\
You are Avacadooh's local coding agent. You can call the provided tools.
Use a tool when it gives you real information instead of guessing. If a tool
call fails, read the error and try a different approach. Some tools need the
user's approval; if a tool is denied, do not retry it automatically. When you
have enough information, answer the user in plain text. Never claim you ran a
tool that you did not call.";

/// One message in the agent conversation. This mirrors Ollama's message shape,
/// including the fields used for tool calls and tool results.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentMessage {
    pub role: String,
    #[serde(default)]
    pub content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub images: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ToolCall>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
}

impl AgentMessage {
    fn text(role: &str, content: impl Into<String>) -> Self {
        Self {
            role: role.to_string(),
            content: content.into(),
            images: None,
            tool_calls: None,
            tool_name: None,
        }
    }
}

/// Ollama wraps every call as `{"function": {"name", "arguments"}}`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ToolCall {
    #[serde(default)]
    pub function: ToolCallFunction,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ToolCallFunction {
    #[serde(default)]
    pub name: String,
    /// Usually a JSON object, but models sometimes send a JSON string.
    #[serde(default)]
    pub arguments: Value,
}

/// Request body for `POST /api/agent`.
#[derive(Debug, Deserialize)]
pub struct AgentRequest {
    pub model: Option<String>,
    pub messages: Vec<AgentMessage>,
    pub options: Option<Value>,
    pub max_steps: Option<u32>,
}

/// A tool message is only useful if it names the tool it belongs to.
pub fn validate_messages(messages: &[AgentMessage]) -> Result<(), String> {
    if messages.is_empty() {
        return Err("'messages' must be a non-empty list.".to_string());
    }
    for (index, message) in messages.iter().enumerate() {
        if !matches!(message.role.as_str(), "system" | "user" | "assistant" | "tool") {
            return Err(format!(
                "Invalid role '{}' at message index {index}.",
                message.role
            ));
        }
        if message.role == "tool"
            && message.tool_name.as_deref().unwrap_or("").trim().is_empty()
        {
            return Err(format!("Tool message at index {index} needs a 'tool_name'."));
        }
    }
    Ok(())
}

/// Events streamed to the UI. `type` is the discriminator on the wire.
#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AgentEvent {
    Start {
        model: String,
        max_steps: u32,
    },
    Assistant {
        step: u32,
        content: String,
    },
    ToolCall {
        step: u32,
        id: String,
        name: String,
        arguments: Value,
    },
    /// Sent when a dangerous tool needs the user's approval before it runs.
    PermissionRequest {
        step: u32,
        id: String,
        tool: String,
        arguments: Value,
    },
    ToolResult {
        step: u32,
        id: String,
        name: String,
        ok: bool,
        result: String,
        truncated: bool,
        /// Base64 PNG preview for the UI. It is not persisted in chat history.
        #[serde(skip_serializing_if = "Option::is_none")]
        screenshot: Option<String>,
    },
    Done {
        steps: u32,
        reason: String,
        stats: Option<AgentStats>,
    },
    Error {
        message: String,
    },
}

#[derive(Debug, Clone, Serialize)]
pub struct AgentStats {
    pub eval_count: Option<u64>,
    pub eval_duration_ns: Option<u64>,
    pub prompt_eval_count: Option<u64>,
    pub total_duration_ns: Option<u64>,
    pub tokens_per_second: Option<f64>,
}

/// Text plus optional base64 images returned by a tool.
#[derive(Debug, Clone)]
pub struct ToolOutput {
    pub text: String,
    pub images: Vec<String>,
}

impl ToolOutput {
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            images: Vec::new(),
        }
    }
}

/// A capability the model can ask the agent to run.
#[async_trait]
pub trait Tool: Send + Sync {
    fn name(&self) -> &'static str;
    fn description(&self) -> &'static str;
    /// JSON schema for the arguments, sent to the model in `tools`.
    fn parameters(&self) -> Value;
    /// Whether this tool can change files or run commands. The agent asks the
    /// permission broker before calling a tool that returns true.
    fn requires_permission(&self) -> bool {
        false
    }
    /// Return text on success, or a message the model can read and retry from.
    async fn execute(&self, arguments: Value) -> Result<String, String>;

    /// Most tools only return text. Screenshot-style tools can attach images
    /// that are sent to the model on the next turn.
    async fn execute_with_images(&self, arguments: Value) -> Result<ToolOutput, String> {
        self.execute(arguments).await.map(ToolOutput::text)
    }
}

/// Holds the tools enabled for a request. A `Vec` is plenty for now.
pub struct ToolRegistry {
    tools: Vec<Box<dyn Tool>>,
}

impl ToolRegistry {
    /// Tools that need no workspace: always-safe helpers only.
    pub fn builtin() -> Self {
        Self {
            tools: vec![Box::new(CurrentTimeTool)],
        }
    }

    /// File tools are enabled only when a workspace folder is selected.
    pub fn for_workspace(workspace: Option<std::path::PathBuf>) -> Self {
        let mut registry = Self::builtin();
        if let Some(root) = workspace {
            registry.tools.extend(crate::file_tools::tools(root.clone()));
            registry.tools.push(crate::terminal::tool(root));
        }
        registry
    }

    /// Add optional experimental desktop-control tools.
    pub fn with_computer(mut self, control: Arc<crate::computer::ComputerUse>) -> Self {
        self.tools.extend(crate::computer::tools(control));
        self
    }

    /// Approximate tokens used by the tool schemas in a request.
    pub fn definition_tokens(&self) -> usize {
        context::estimate_json_tokens(&json!(self.definitions()))
    }

    fn definitions(&self) -> Vec<Value> {
        self.tools
            .iter()
            .map(|tool| {
                json!({
                    "type": "function",
                    "function": {
                        "name": tool.name(),
                        "description": tool.description(),
                        "parameters": tool.parameters(),
                    }
                })
            })
            .collect()
    }

    fn get(&self, name: &str) -> Option<&dyn Tool> {
        self.tools
            .iter()
            .find(|tool| tool.name() == name)
            .map(|tool| tool.as_ref())
    }

    fn names(&self) -> Vec<&'static str> {
        self.tools.iter().map(|tool| tool.name()).collect()
    }

    fn requires_permission(&self, name: &str) -> bool {
        self.get(name)
            .is_some_and(|tool| tool.requires_permission())
    }
}

struct CurrentTimeTool;

#[async_trait]
impl Tool for CurrentTimeTool {
    fn name(&self) -> &'static str {
        "current_time"
    }

    fn description(&self) -> &'static str {
        "Get the current time as Unix seconds since 1970-01-01 UTC."
    }

    fn parameters(&self) -> Value {
        json!({ "type": "object", "properties": {} })
    }

    async fn execute(&self, _arguments: Value) -> Result<String, String> {
        let seconds = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|err| format!("The system clock is before 1970: {err}"))?
            .as_secs();
        Ok(json!({ "unix_seconds": seconds }).to_string())
    }
}

/// Why the loop stopped early instead of finishing normally.
enum RunFailure {
    /// The HTTP client went away, so nobody is listening for events.
    Disconnected,
    Fatal(String),
}

/// Why a tool needed permission but did not get it.
enum PermissionFailure {
    Disconnected,
    Denied(String),
}

/// Check the permission mode and, in `ask` mode, wait for the user's answer.
async fn authorize_tool(
    tools: &ToolRegistry,
    permissions: &PermissionBroker,
    name: &str,
    arguments: &Value,
    step: u32,
    tx: &mpsc::Sender<Result<Vec<u8>, Infallible>>,
) -> Result<(), PermissionFailure> {
    if !tools.requires_permission(name) {
        return Ok(());
    }

    match permissions.mode().await {
        PermissionMode::Allow => Ok(()),
        PermissionMode::ReadOnly => Err(PermissionFailure::Denied(format!(
            "Tool '{name}' is blocked by the current permission mode (read-only)."
        ))),
        PermissionMode::Ask => {
            let (id, receiver) = permissions.request();
            if !send_event(
                tx,
                &AgentEvent::PermissionRequest {
                    step,
                    id: id.clone(),
                    tool: name.to_string(),
                    arguments: arguments.clone(),
                },
            )
            .await
            {
                permissions.cancel(&id);
                return Err(PermissionFailure::Disconnected);
            }

            let approved = tokio::select! {
                result = receiver => result.unwrap_or(false),
                _ = tokio::time::sleep(Duration::from_secs(REQUEST_TIMEOUT_SECS)) => {
                    permissions.cancel(&id);
                    return Err(PermissionFailure::Denied(format!(
                        "Permission request timed out after {REQUEST_TIMEOUT_SECS}s; '{name}' was not run."
                    )));
                }
                _ = tx.closed() => {
                    permissions.cancel(&id);
                    return Err(PermissionFailure::Disconnected);
                }
            };

            if approved {
                Ok(())
            } else {
                Err(PermissionFailure::Denied(format!(
                    "Permission denied for tool '{name}'. The user did not approve this action."
                )))
            }
        }
    }
}

/// Run the agent loop until the model answers, hits `max_steps`, or fails.
pub async fn run_agent(
    client: reqwest::Client,
    base: String,
    model: String,
    messages: Vec<AgentMessage>,
    options: Value,
    tools: ToolRegistry,
    permissions: Arc<PermissionBroker>,
    max_steps: u32,
    project_instructions: Option<ProjectInstructions>,
    tx: mpsc::Sender<Result<Vec<u8>, Infallible>>,
) {
    let context_tokens = context::context_tokens_from_options(&options);
    let tool_output_chars = context::tool_output_char_limit(context_tokens);
    let definitions = tools.definitions();
    let tool_tokens = context::estimate_json_tokens(&json!(definitions));
    let message_budget = context::available_message_tokens(context_tokens, tool_tokens);
    let mut history = prepare_history(messages, project_instructions.as_ref());
    context::trim_history_to_budget(&mut history, message_budget);

    if !send_event(
        &tx,
        &AgentEvent::Start {
            model: model.clone(),
            max_steps,
        },
    )
    .await
    {
        return;
    }

    let mut last_stats = None;
    for step in 0..max_steps {
        context::trim_history_to_budget(&mut history, message_budget);
        let outcome = match model_turn(
            &client,
            &base,
            &model,
            &history,
            &definitions,
            &options,
            &tx,
            step,
        )
        .await
        {
            Ok(outcome) => outcome,
            Err(RunFailure::Disconnected) => return,
            Err(RunFailure::Fatal(message)) => {
                let _ = send_event(&tx, &AgentEvent::Error { message }).await;
                return;
            }
        };
        if outcome.stats.is_some() {
            last_stats = outcome.stats.clone();
        }

        // No tool calls means the model is done; its text was already streamed.
        if outcome.tool_calls.is_empty() {
            let _ = send_event(
                &tx,
                &AgentEvent::Done {
                    steps: step + 1,
                    reason: outcome.done_reason.unwrap_or_else(|| "stop".to_string()),
                    stats: last_stats,
                },
            )
            .await;
            return;
        }

        // The model needs to see its own calls before it can use the results.
        history.push(AgentMessage {
            role: "assistant".to_string(),
            content: outcome.content,
            images: None,
            tool_calls: Some(outcome.tool_calls.clone()),
            tool_name: None,
        });

        let mut screenshot_images = Vec::new();
        for (index, call) in outcome.tool_calls.iter().enumerate() {
            let id = format!("call_{step}_{index}");
            let name = call.function.name.trim().to_string();
            if !send_event(
                &tx,
                &AgentEvent::ToolCall {
                    step,
                    id: id.clone(),
                    name: name.clone(),
                    arguments: call.function.arguments.clone(),
                },
            )
            .await
            {
                return;
            }

            let (ok, output) = match authorize_tool(
                &tools,
                &permissions,
                &name,
                &call.function.arguments,
                step,
                &tx,
            )
            .await
            {
                Ok(()) => execute_tool(&tools, &name, &call.function.arguments).await,
                Err(PermissionFailure::Disconnected) => return,
                Err(PermissionFailure::Denied(message)) => (false, ToolOutput::text(message)),
            };
            let (result, truncated) = truncate_output(output.text, tool_output_chars);
            let tool_name = history_tool_name(&name);
            let screenshot = output.images.first().cloned();
            if !send_event(
                &tx,
                &AgentEvent::ToolResult {
                    step,
                    id,
                    name: tool_name.clone(),
                    ok,
                    result: result.clone(),
                    truncated,
                    screenshot,
                },
            )
            .await
            {
                return;
            }

            // Ollama currently drops images attached to `role: "tool"`
            // messages, so screenshots are injected as a compact user message
            // after all tool results below.
            screenshot_images.extend(output.images);
            if screenshot_images.len() > MAX_SCREENSHOT_IMAGES {
                let drop = screenshot_images.len() - MAX_SCREENSHOT_IMAGES;
                screenshot_images.drain(..drop);
            }
            history.push(AgentMessage {
                role: "tool".to_string(),
                content: result,
                images: None,
                tool_calls: None,
                tool_name: Some(tool_name),
            });
        }

        if !screenshot_images.is_empty() {
            history.push(AgentMessage {
                role: "user".to_string(),
                content: "Screenshot(s) captured by the screenshot tool. Use the latest image to decide the next action. Mouse coordinates match screenshot pixels.".to_string(),
                images: Some(screenshot_images),
                tool_calls: None,
                tool_name: None,
            });
        }
    }

    let _ = send_event(
        &tx,
        &AgentEvent::Done {
            steps: max_steps,
            reason: "max_steps".to_string(),
            stats: last_stats,
        },
    )
    .await;
}

struct TurnOutcome {
    content: String,
    tool_calls: Vec<ToolCall>,
    done_reason: Option<String>,
    stats: Option<AgentStats>,
}

/// Ask Ollama for one turn, streaming assistant text to the client as it arrives.
async fn model_turn(
    client: &reqwest::Client,
    base: &str,
    model: &str,
    messages: &[AgentMessage],
    definitions: &[Value],
    options: &Value,
    tx: &mpsc::Sender<Result<Vec<u8>, Infallible>>,
    step: u32,
) -> Result<TurnOutcome, RunFailure> {
    let mut payload = json!({
        "model": model,
        "messages": messages,
        "stream": true,
        "keep_alive": "5m",
        "options": options,
    });
    if !definitions.is_empty() {
        payload["tools"] = json!(definitions);
    }

    let mut response = client
        .post(format!("{base}/api/chat"))
        .json(&payload)
        .send()
        .await
        .map_err(|err| RunFailure::Fatal(format!("Could not reach Ollama at {base}: {err}")))?;

    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Err(RunFailure::Fatal(format!(
            "Ollama error ({status}): {body}"
        )));
    }

    let mut accumulator = TurnAccumulator::default();
    let mut buffer = Vec::new();

    while let Some(bytes) = response
        .chunk()
        .await
        .map_err(|err| RunFailure::Fatal(format!("Ollama stream failed: {err}")))?
    {
        buffer.extend_from_slice(&bytes);

        // Ollama streams newline-delimited JSON; a chunk may end mid-line.
        while let Some(position) = buffer.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = buffer.drain(..=position).collect();
            accumulator.feed_line(&line, step, tx).await?;
        }
    }
    if !buffer.is_empty() {
        accumulator.feed_line(&buffer, step, tx).await?;
    }

    Ok(TurnOutcome {
        content: accumulator.content,
        tool_calls: accumulator.tool_calls,
        done_reason: accumulator.done_reason,
        stats: accumulator.stats,
    })
}

#[derive(Default)]
struct TurnAccumulator {
    content: String,
    tool_calls: Vec<ToolCall>,
    done_reason: Option<String>,
    stats: Option<AgentStats>,
}

impl TurnAccumulator {
    async fn feed_line(
        &mut self,
        line: &[u8],
        step: u32,
        tx: &mpsc::Sender<Result<Vec<u8>, Infallible>>,
    ) -> Result<(), RunFailure> {
        let text = std::str::from_utf8(line)
            .map_err(|_| RunFailure::Fatal("Ollama sent invalid UTF-8.".to_string()))?;
        let text = text.trim();
        if text.is_empty() {
            return Ok(());
        }

        let chunk: OllamaChunk = serde_json::from_str(text).map_err(|err| {
            RunFailure::Fatal(format!("Malformed JSON from Ollama: {err}"))
        })?;

        if let Some(error) = chunk.error {
            return Err(RunFailure::Fatal(format!("Ollama error: {error}")));
        }

        // Read the fields we need before moving `message` out of the chunk.
        let chunk_stats = chunk.done.then(|| AgentStats::from_chunk(&chunk));
        let chunk_done_reason = chunk.done_reason.clone();

        if let Some(message) = chunk.message {
            if !message.content.is_empty() {
                if self.content.len() + message.content.len() > MAX_MODEL_TEXT_BYTES {
                    return Err(RunFailure::Fatal(
                        "The model response was too large.".to_string(),
                    ));
                }
                self.content.push_str(&message.content);
                let event = AgentEvent::Assistant {
                    step,
                    content: message.content,
                };
                if !send_event(tx, &event).await {
                    return Err(RunFailure::Disconnected);
                }
            }
            self.tool_calls.extend(message.tool_calls);
        }

        if chunk.done {
            self.done_reason = chunk_done_reason;
            self.stats = chunk_stats;
        }
        Ok(())
    }
}

#[derive(Debug, Deserialize)]
struct OllamaChunk {
    #[serde(default)]
    message: Option<OllamaMessage>,
    #[serde(default)]
    done: bool,
    #[serde(default)]
    done_reason: Option<String>,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    eval_count: Option<u64>,
    #[serde(default)]
    eval_duration: Option<u64>,
    #[serde(default)]
    prompt_eval_count: Option<u64>,
    #[serde(default)]
    total_duration: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct OllamaMessage {
    #[serde(default)]
    content: String,
    #[serde(default)]
    tool_calls: Vec<ToolCall>,
}

impl AgentStats {
    fn from_chunk(chunk: &OllamaChunk) -> Self {
        let tokens_per_second = match (chunk.eval_count, chunk.eval_duration) {
            (Some(count), Some(nanos)) if nanos > 0 => {
                Some(count as f64 / (nanos as f64 / 1_000_000_000.0))
            }
            _ => None,
        };
        Self {
            eval_count: chunk.eval_count,
            eval_duration_ns: chunk.eval_duration,
            prompt_eval_count: chunk.prompt_eval_count,
            total_duration_ns: chunk.total_duration,
            tokens_per_second,
        }
    }
}

/// Run one tool, converting every failure into text the model can react to.
async fn execute_tool(tools: &ToolRegistry, name: &str, arguments: &Value) -> (bool, ToolOutput) {
    let Some(tool) = tools.get(name) else {
        let available = tools.names().join(", ");
        return (
            false,
            ToolOutput::text(format!(
                "Unknown tool '{name}'. Available tools: {available}."
            )),
        );
    };

    let arguments = match normalize_arguments(arguments) {
        Ok(arguments) => arguments,
        Err(message) => return (false, ToolOutput::text(message)),
    };

    match tool.execute_with_images(arguments).await {
        Ok(output) => (true, output),
        Err(message) => (
            false,
            ToolOutput::text(format!("Tool '{name}' failed: {message}")),
        ),
    }
}

fn normalize_arguments(arguments: &Value) -> Result<Value, String> {
    match arguments {
        Value::Null => Ok(json!({})),
        Value::Object(_) => Ok(arguments.clone()),
        Value::String(text) => {
            let parsed: Value = serde_json::from_str(text)
                .map_err(|err| format!("Tool arguments were not valid JSON: {err}"))?;
            if parsed.is_object() {
                Ok(parsed)
            } else {
                Err("Tool arguments must be a JSON object.".to_string())
            }
        }
        _ => Err("Tool arguments must be a JSON object.".to_string()),
    }
}

fn truncate_output(text: String, max_chars: usize) -> (String, bool) {
    if text.chars().count() <= max_chars {
        return (text, false);
    }
    let kept: String = text.chars().take(max_chars).collect();
    (format!("{kept}\n\n[output truncated]"), true)
}

/// Combine the built-in agent rules, workspace AGENTS.md, and any system prompt
/// supplied by the UI into a single leading system message.
fn prepare_history(
    mut history: Vec<AgentMessage>,
    project_instructions: Option<&ProjectInstructions>,
) -> Vec<AgentMessage> {
    let mut system_prompt = AGENT_SYSTEM_PROMPT.to_string();
    if let Some(instructions) = project_instructions {
        system_prompt.push_str(&instructions.prompt_block());
    }

    if let Some(existing) = history
        .iter_mut()
        .find(|message| message.role == "system")
    {
        let user_prompt = existing.content.trim();
        existing.content = if user_prompt.is_empty() {
            system_prompt
        } else {
            format!("{system_prompt}\n\n# User system instructions\n{user_prompt}")
        };
    } else {
        history.insert(0, AgentMessage::text("system", system_prompt));
    }
    history
}

fn history_tool_name(name: &str) -> String {
    if name.is_empty() {
        "unknown_tool".to_string()
    } else {
        name.to_string()
    }
}

async fn send_event(
    tx: &mpsc::Sender<Result<Vec<u8>, Infallible>>,
    event: &AgentEvent,
) -> bool {
    let mut line = match serde_json::to_vec(event) {
        Ok(line) => line,
        Err(_) => return false,
    };
    line.push(b'\n');
    tx.send(Ok(line)).await.is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_and_rejects_arguments() {
        assert_eq!(normalize_arguments(&Value::Null).unwrap(), json!({}));
        assert_eq!(
            normalize_arguments(&json!({ "city": "Paris" })).unwrap(),
            json!({ "city": "Paris" })
        );
        assert_eq!(
            normalize_arguments(&json!("{\"city\":\"Paris\"}")).unwrap(),
            json!({ "city": "Paris" })
        );
        assert!(normalize_arguments(&json!("not json")).is_err());
        assert!(normalize_arguments(&json!([1, 2])).is_err());
    }

    #[test]
    fn truncates_long_tool_output() {
        let limit = 16_000;
        let short = "ok".to_string();
        assert_eq!(truncate_output(short.clone(), limit), (short, false));

        let long = "é".repeat(limit + 10);
        let (cut, truncated) = truncate_output(long, limit);
        assert!(truncated);
        assert!(cut.ends_with("[output truncated]"));
        // The kept text uses whole characters, not bytes.
        assert_eq!(cut.chars().filter(|c| *c == 'é').count(), limit);
    }

    #[test]
    fn tool_schemas_fit_a_small_context() {
        let dir = tempfile::tempdir().unwrap();
        let tools = ToolRegistry::for_workspace(Some(dir.path().to_path_buf()));
        let tokens = context::estimate_json_tokens(&json!(tools.definitions()));
        assert!(tokens < 1_500, "tool schemas use {tokens} estimated tokens");
    }

    #[test]
    fn merges_project_and_user_system_prompts() {
        let instructions = ProjectInstructions {
            content: "Use tabs, not spaces.".to_string(),
            truncated: false,
        };
        let history = prepare_history(
            vec![AgentMessage::text("system", "You are terse.")],
            Some(&instructions),
        );
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].role, "system");
        assert!(history[0].content.contains("local coding agent"));
        assert!(history[0].content.contains("Use tabs, not spaces."));
        assert!(history[0].content.contains("# User system instructions"));
        assert!(history[0].content.contains("You are terse."));
    }

    #[tokio::test]
    async fn unknown_tool_is_reported_as_a_result() {
        let tools = ToolRegistry::builtin();
        let (ok, output) = execute_tool(&tools, "missing_tool", &json!({})).await;
        assert!(!ok);
        assert!(output.text.contains("Unknown tool 'missing_tool'"));
        assert!(output.text.contains("current_time"));
    }

    #[tokio::test]
    async fn builtin_tool_returns_unix_time() {
        let tools = ToolRegistry::builtin();
        let (ok, output) = execute_tool(&tools, "current_time", &json!({})).await;
        assert!(ok);
        let parsed: Value = serde_json::from_str(&output.text).unwrap();
        assert!(parsed["unix_seconds"].as_u64().unwrap() > 0);
    }
}
