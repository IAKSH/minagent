use crate::config::Config;
use crate::llm::{ApiMessage, ChatRequest};
use crate::model::ResolvedModel;
use crate::session::{Message, Role};

pub fn should_compact(estimated: usize, config: &Config, model: &ResolvedModel) -> bool {
    estimated > crate::context::threshold_tokens(config, model)
}

/// Choose a prefix boundary that keeps the most recent messages while never
/// splitting an assistant tool_calls message from its tool results.
pub fn pick_cut(messages: &[Message], keep_recent: usize) -> Option<usize> {
    let length = messages.len();
    if length <= 1 {
        return None;
    }
    let minimum_removed = 1;
    let mut cut = length.saturating_sub(keep_recent).max(minimum_removed);
    // hidden 的 user 消息是绑定在紧邻 assistant 上的续写提示，不能作为切割边界。
    while cut < length && (messages[cut].role != Role::User || messages[cut].hidden) {
        cut += 1;
    }
    if cut >= length {
        cut = length.saturating_sub(keep_recent).max(minimum_removed);
        while cut < length && messages[cut].hidden {
            cut += 1;
        }
    }
    while cut > 1
        && messages[cut - 1].role == Role::Assistant
        && !messages[cut - 1].tool_calls.is_empty()
    {
        cut += 1;
    }
    if cut >= length || cut == 0 {
        return None;
    }
    if messages[cut].role == Role::Tool {
        return None;
    }
    Some(cut)
}

pub fn transcript(
    messages: &[Message],
    summary: Option<&str>,
    per_message_chars: usize,
    total_chars: usize,
) -> String {
    let mut output = String::new();
    if let Some(summary) = summary {
        output.push_str("[此前摘要]\n");
        output.push_str(&truncate(summary, total_chars / 3));
        output.push_str("\n\n");
    }
    for message in messages {
        let role = match message.role {
            Role::User => "user",
            Role::Assistant => "assistant",
            Role::Tool => "tool",
            Role::System => "system",
        };
        let content = truncate(&message.content, per_message_chars);
        let line = format!("[{role}] {content}\n\n");
        if output.len() + line.len() > total_chars {
            output.push_str("…（后续消息因长度截断）\n");
            break;
        }
        output.push_str(&line);
    }
    output
}

pub fn compression_request(
    config: &Config,
    model: &ResolvedModel,
    transcript: &str,
) -> ChatRequest {
    let system = "You compress conversation history for an autonomous agent. Rewrite the conversation into a compact, factual summary in the same language as the conversation. Preserve: user goals and constraints, decisions already made, file paths, commands executed and their key outputs, errors, pending tasks, and user preferences. Omit greetings, chit-chat and redundant detail. Output plain text only, no preamble, no markdown fences.".to_string();
    ChatRequest {
        model: model.model.clone(),
        messages: vec![
            ApiMessage::system(system),
            ApiMessage::user(format!("Conversation:\n\n{transcript}")),
        ],
        tools: Vec::new(),
        temperature: 0.2,
        max_tokens: config.context.summary_max_tokens,
        reasoning_effort: None,
        extra_body: None,
        include_usage: false,
        session_id: None,
    }
}

fn truncate(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut truncated: String = text.chars().take(max_chars).collect();
    truncated.push('…');
    truncated
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::ToolCall;

    fn user(text: &str) -> Message {
        Message::user(text)
    }

    fn assistant_with_tool() -> Message {
        Message::assistant(
            "",
            None,
            vec![ToolCall {
                id: "call_1".to_string(),
                name: "run_command".to_string(),
                arguments: "{}".to_string(),
            }],
        )
    }

    #[test]
    fn picks_user_boundary() {
        let messages = vec![
            user("u1"),
            Message::assistant("a1", None, vec![]),
            user("u2"),
            Message::assistant("a2", None, vec![]),
            user("u3"),
        ];
        let cut = pick_cut(&messages, 2).unwrap();
        assert_eq!(cut, 4);
    }

    #[test]
    fn does_not_split_tool_pairs() {
        let messages = vec![
            user("u1"),
            assistant_with_tool(),
            Message::tool("call_1", "result", false),
            user("u2"),
            Message::assistant("done", None, vec![]),
        ];
        let cut = pick_cut(&messages, 3).unwrap();
        assert_ne!(cut, 2, "tail must not start with an orphan tool message");
        assert_eq!(messages[cut].role, Role::User);
    }

    #[test]
    fn refuses_tiny_conversation() {
        assert!(pick_cut(&[user("only")], 4).is_none());
        assert!(pick_cut(&[], 4).is_none());
    }
}
