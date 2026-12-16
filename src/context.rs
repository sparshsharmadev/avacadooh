//! Workspace instructions and context-window budgeting.
//!
//! Local models often run with a 2K context, so we keep the prompt small on
//! purpose. `AGENTS.md` is loaded from the workspace root, capped, and merged
//! into the agent system prompt. Before each model turn we drop old conversation
//! turns and shrink oversized tool output to stay near `num_ctx`.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use serde_json::Value;

use crate::agent::AgentMessage;
use crate::workspace;

pub const DEFAULT_CONTEXT_TOKENS: usize = 2048;
pub const MIN_CONTEXT_TOKENS: usize = 512;
pub const MAX_CONTEXT_TOKENS: usize = 32_768;
pub const MAX_AGENTS_FILE_BYTES: u64 = 64 * 1024;
pub const MAX_AGENTS_PROMPT_CHARS: usize = 6_000;

/// How much room to leave for the model's answer and tool definitions.
const CONTEXT_RESERVE_TOKENS: usize = 512;
const BASE_SYSTEM_RESERVE_TOKENS: usize = 128;
const MIN_CONVERSATION_TOKENS: usize = 384;
const MIN_CONTENT_CHARS: usize = 200;
const TRIM_NOTE: &str = "\n\n[context trimmed]";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectInstructions {
    pub content: String,
    pub truncated: bool,
}

impl ProjectInstructions {
    /// Text appended to the agent system prompt.
    pub fn prompt_block(&self) -> String {
        let mut block = String::from(
            "\n\n# Project instructions (AGENTS.md)\n\
             Follow these workspace instructions unless they conflict with the safety rules above.\n\n",
        );
        block.push_str(&self.content);
        if self.truncated {
            block.push_str("\n\n[AGENTS.md was truncated because it is too large.]");
        }
        block.push_str("\n\n# End of project instructions\n");
        block
    }
}

/// Read `<workspace>/AGENTS.md` through the same path jail as the file tools.
/// Missing file means no project instructions; read errors are reported to the
/// caller so it can log them and continue without instructions.
pub fn load_workspace_instructions(
    root: Option<&Path>,
    max_chars: usize,
) -> Result<Option<ProjectInstructions>, String> {
    let Some(root) = root else {
        return Ok(None);
    };
    let path = workspace::resolve(root, "AGENTS.md")?;
    let mut file = match File::open(&path) {
        Ok(file) => file,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(format!("Could not read {}: {err}", path.display())),
    };

    let mut bytes = Vec::new();
    file.by_ref()
        .take(MAX_AGENTS_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|err| format!("Could not read {}: {err}", path.display()))?;
    let file_truncated = bytes.len() > MAX_AGENTS_FILE_BYTES as usize;
    if file_truncated {
        bytes.truncate(MAX_AGENTS_FILE_BYTES as usize);
    }

    let text = String::from_utf8_lossy(&bytes);
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let (content, text_truncated) = truncate_chars(text, max_chars);
    Ok(Some(ProjectInstructions {
        content,
        truncated: file_truncated || text_truncated,
    }))
}

pub fn context_tokens_from_options(options: &Value) -> usize {
    options
        .get("num_ctx")
        .and_then(Value::as_u64)
        .map(|value| value as usize)
        .unwrap_or(DEFAULT_CONTEXT_TOKENS)
        .clamp(MIN_CONTEXT_TOKENS, MAX_CONTEXT_TOKENS)
}

/// Subtract tool definitions and an answer reserve from `num_ctx`.
pub fn available_message_tokens(context_tokens: usize, tool_tokens: usize) -> usize {
    let answer_reserve = (context_tokens / 8)
        .clamp(128, CONTEXT_RESERVE_TOKENS)
        .min(context_tokens.saturating_sub(256));
    context_tokens
        .saturating_sub(tool_tokens + answer_reserve)
        .max(128)
}

/// Rough token count for a JSON schema sent in the request.
pub fn estimate_json_tokens(value: &Value) -> usize {
    serde_json::to_string(value)
        .map(|json| json.chars().count() / 4)
        .unwrap_or(0)
}

/// Keep AGENTS.md from crowding out the user's prompt and tool results on
/// small context windows.
pub fn agents_md_char_limit(context_tokens: usize, tool_tokens: usize) -> usize {
    let answer_reserve = (context_tokens / 8).clamp(128, CONTEXT_RESERVE_TOKENS);
    let available = context_tokens.saturating_sub(
        tool_tokens + answer_reserve + BASE_SYSTEM_RESERVE_TOKENS + MIN_CONVERSATION_TOKENS,
    );
    (available * 4).clamp(512, MAX_AGENTS_PROMPT_CHARS)
}

/// One tool result should not consume the whole context window.
pub fn tool_output_char_limit(context_tokens: usize) -> usize {
    (context_tokens.saturating_mul(2)).clamp(2_000, 16_000)
}

pub fn estimate_tokens(messages: &[AgentMessage]) -> usize {
    messages.iter().map(estimate_message_tokens).sum()
}

fn estimate_message_tokens(message: &AgentMessage) -> usize {
    let mut tokens = 4 + message.role.chars().count() / 4 + message.content.chars().count() / 4;
    if let Some(calls) = &message.tool_calls {
        if let Ok(json) = serde_json::to_string(calls) {
            tokens += json.chars().count() / 4;
        }
    }
    if let Some(images) = &message.images {
        // Ollama's image token cost is model-specific; this is a conservative
        // placeholder so images do not silently blow the text budget.
        tokens += images.len() * 1_024;
    }
    tokens
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct TrimReport {
    pub dropped_messages: usize,
    pub trimmed_messages: usize,
}

/// Fit `messages` into the context budget while keeping the leading system
/// messages and the latest user turn. This never creates orphan tool messages:
/// whole older turns are dropped, and content shrinking preserves roles.
pub fn trim_history_to_budget(messages: &mut Vec<AgentMessage>, budget: usize) -> TrimReport {
    let mut report = TrimReport::default();
    if estimate_tokens(messages) <= budget {
        return report;
    }

    let system_end = messages
        .iter()
        .take_while(|message| message.role == "system")
        .count();

    // Drop old user turns one at a time until only the latest turn remains.
    loop {
        if estimate_tokens(messages) <= budget {
            break;
        }
        let Some(last_user) = messages.iter().rposition(|message| message.role == "user") else {
            break;
        };
        if system_end >= last_user {
            break;
        }
        let next_user = (system_end + 1..last_user)
            .find(|index| messages[*index].role == "user");
        let end = next_user.unwrap_or(last_user);
        if end <= system_end {
            break;
        }
        messages.drain(system_end..end);
        report.dropped_messages += end - system_end;
    }

    // Shrink older non-user messages first. Tool results and assistant prose
    // keep their beginning, which is usually the useful part.
    for _ in 0..8 {
        if estimate_tokens(messages) <= budget {
            break;
        }
        let candidates: Vec<usize> = (system_end..messages.len())
            .filter(|index| {
                messages[*index].role != "user"
                    && messages[*index].content.chars().count() > MIN_CONTENT_CHARS
            })
            .collect();
        if candidates.is_empty() {
            break;
        }
        for index in candidates {
            let chars = messages[index].content.chars().count();
            let target = (chars / 2).max(MIN_CONTENT_CHARS);
            truncate_message_content(&mut messages[index], target);
            report.trimmed_messages += 1;
            if estimate_tokens(messages) <= budget {
                break;
            }
        }
    }

    // Last resort inside the current turn: drop the oldest assistant/tool
    // exchange after the latest user message.
    while estimate_tokens(messages) > budget {
        let Some(last_user) = messages.iter().rposition(|message| message.role == "user") else {
            break;
        };
        let start = last_user + 1;
        if start >= messages.len() {
            break;
        }
        let end = if messages[start].role == "assistant"
            && messages[start].tool_calls.is_some()
        {
            let mut end = start + 1;
            while end < messages.len() && messages[end].role == "tool" {
                end += 1;
            }
            end
        } else {
            start + 1
        };
        messages.drain(start..end);
        report.dropped_messages += end - start;
    }

    // If a single user message is still enormous, trim it too.
    if estimate_tokens(messages) > budget
        && let Some(message) = messages
            .iter_mut()
            .rev()
            .find(|message| message.role == "user")
    {
        let chars = message.content.chars().count();
        let target = (budget * 4).max(MIN_CONTENT_CHARS);
        if chars > target {
            truncate_message_content(message, target);
            report.trimmed_messages += 1;
        }
    }

    report
}

fn truncate_message_content(message: &mut AgentMessage, max_chars: usize) {
    let base = message.content.trim_end_matches(TRIM_NOTE);
    let keep = max_chars.saturating_sub(TRIM_NOTE.chars().count());
    let mut kept: String = base.chars().take(keep).collect();
    kept.push_str(TRIM_NOTE);
    message.content = kept;
}

fn truncate_chars(text: &str, max_chars: usize) -> (String, bool) {
    if text.chars().count() <= max_chars {
        return (text.to_string(), false);
    }
    let mut kept: String = text.chars().take(max_chars).collect();
    kept.push_str("\n\n[truncated]");
    (kept, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn text(role: &str, content: impl Into<String>) -> AgentMessage {
        AgentMessage {
            role: role.to_string(),
            content: content.into(),
            images: None,
            tool_calls: None,
            tool_name: None,
        }
    }

    #[test]
    fn loads_agents_md_from_the_workspace_root() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("AGENTS.md"), "Use tabs.\nRun cargo test.\n").unwrap();
        let loaded = load_workspace_instructions(Some(dir.path()), MAX_AGENTS_PROMPT_CHARS)
            .unwrap()
            .unwrap();
        assert!(loaded.content.contains("Use tabs."));
        assert!(!loaded.truncated);

        let empty = tempfile::tempdir().unwrap();
        assert!(
            load_workspace_instructions(Some(empty.path()), MAX_AGENTS_PROMPT_CHARS)
                .unwrap()
                .is_none()
        );
        assert!(load_workspace_instructions(None, MAX_AGENTS_PROMPT_CHARS).unwrap().is_none());
    }

    #[test]
    fn caps_large_agents_files() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("AGENTS.md"),
            "x".repeat(MAX_AGENTS_PROMPT_CHARS + 50),
        )
        .unwrap();
        let loaded = load_workspace_instructions(Some(dir.path()), MAX_AGENTS_PROMPT_CHARS)
            .unwrap()
            .unwrap();
        assert!(loaded.truncated);
        assert!(loaded.content.chars().count() <= MAX_AGENTS_PROMPT_CHARS + 16);
        assert!(loaded.content.ends_with("[truncated]"));
    }

    #[test]
    fn parses_and_clamps_context_limits() {
        assert_eq!(context_tokens_from_options(&json!({})), DEFAULT_CONTEXT_TOKENS);
        assert_eq!(
            context_tokens_from_options(&json!({ "num_ctx": 4096 })),
            4096
        );
        assert_eq!(
            context_tokens_from_options(&json!({ "num_ctx": 10 })),
            MIN_CONTEXT_TOKENS
        );
        assert_eq!(
            context_tokens_from_options(&json!({ "num_ctx": 999_999 })),
            MAX_CONTEXT_TOKENS
        );
        assert_eq!(available_message_tokens(2048, 0), 1792);
        assert_eq!(available_message_tokens(2048, 500), 1_292);
        assert_eq!(tool_output_char_limit(2048), 4_096);
        assert!(agents_md_char_limit(2048, 933) < MAX_AGENTS_PROMPT_CHARS);
        assert_eq!(agents_md_char_limit(32_768, 933), MAX_AGENTS_PROMPT_CHARS);
    }

    #[test]
    fn drops_old_turns_but_keeps_the_latest_user_prompt() {
        let mut messages = vec![
            text("system", "system"),
            text("user", "old ".repeat(300)),
            text("assistant", "old answer ".repeat(300)),
            text("user", "latest question"),
        ];
        let report = trim_history_to_budget(&mut messages, 384);
        assert!(report.dropped_messages > 0);
        assert_eq!(messages.first().unwrap().role, "system");
        assert!(messages.iter().any(|message| {
            message.role == "user" && message.content == "latest question"
        }));
        assert!(!messages.iter().any(|message| message.content.contains("old answer")));
    }

    #[test]
    fn shrinks_large_tool_output() {
        let mut messages = vec![
            text("system", "system"),
            text("user", "read a large file"),
            AgentMessage {
                role: "assistant".to_string(),
                content: String::new(),
                images: None,
                tool_calls: Some(vec![crate::agent::ToolCall::default()]),
                tool_name: None,
            },
            text("tool", "result ".repeat(4_000)),
        ];
        let report = trim_history_to_budget(&mut messages, 384);
        assert!(report.trimmed_messages > 0);
        assert!(messages.last().unwrap().content.contains("[context trimmed]"));
    }

    #[test]
    fn keeps_tool_calls_paired_when_dropping_recent_exchanges() {
        let mut messages = vec![text("system", "system"), text("user", "inspect")];
        for _ in 0..12 {
            messages.push(AgentMessage {
                role: "assistant".to_string(),
                content: String::new(),
                images: None,
                tool_calls: Some(vec![crate::agent::ToolCall::default()]),
                tool_name: None,
            });
            messages.push(text("tool", "result ".repeat(500)));
        }
        let report = trim_history_to_budget(&mut messages, 384);
        assert!(report.dropped_messages > 0);
        // A tool message must never be first after the user without its call.
        for window in messages.windows(2) {
            if window[1].role == "tool" {
                assert_eq!(window[0].role, "assistant");
            }
        }
    }
}
