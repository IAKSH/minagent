use serde_json::Value;

use crate::llm::ToolSpec;
use crate::session::{Message, Role};

fn is_wide(c: char) -> bool {
    matches!(
        c as u32,
        0x1100..=0x115F
            | 0x2E80..=0xA4CF
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFE30..=0xFE4F
            | 0xFF00..=0xFFEF
            | 0x1F300..=0x1FAFF
            | 0x20000..=0x3FFFD
    )
}

/// Cheap token estimate: ASCII ≈ 3.6 chars/token, CJK/emoji ≈ 1 token/char.
pub fn estimate_tokens(text: &str) -> usize {
    if text.is_empty() {
        return 0;
    }
    let mut ascii = 0usize;
    let mut wide = 0usize;
    for c in text.chars() {
        if is_wide(c) {
            wide += 1;
        } else {
            ascii += 1;
        }
    }
    let mut tokens = (ascii as f64 / 3.6).ceil() as usize + wide;
    if tokens == 0 {
        tokens = 1;
    }
    tokens
}

pub fn estimate_json(value: &Value) -> usize {
    match value {
        Value::Null | Value::Bool(_) | Value::Number(_) => 1,
        Value::String(text) => estimate_tokens(text),
        Value::Array(items) => items.iter().map(estimate_json).sum::<usize>() + items.len(),
        Value::Object(map) => {
            map.iter()
                .map(|(key, value)| estimate_tokens(key) + estimate_json(value))
                .sum::<usize>()
                + map.len()
        }
    }
}

pub fn estimate_message(message: &Message) -> usize {
    let mut tokens = estimate_tokens(&message.content) + 4;
    for call in &message.tool_calls {
        tokens += estimate_tokens(&call.name);
        if let Ok(args) = serde_json::from_str::<Value>(&call.arguments) {
            tokens += estimate_json(&args);
        } else {
            tokens += estimate_tokens(&call.arguments);
        }
    }
    if message.role == Role::Tool {
        tokens += 2;
    }
    tokens
}

pub fn estimate_messages(messages: &[Message]) -> usize {
    messages.iter().map(estimate_message).sum()
}

pub fn estimate_tool_specs(tools: &[ToolSpec]) -> usize {
    tools
        .iter()
        .map(|tool| {
            estimate_tokens(&tool.name)
                + estimate_tokens(&tool.description)
                + estimate_json(&tool.parameters)
                + 8
        })
        .sum()
}

pub fn estimate_request(
    system: &str,
    summary: Option<&str>,
    messages: &[Message],
    tools: &[ToolSpec],
) -> usize {
    estimate_tokens(system)
        + summary.map(estimate_tokens).unwrap_or(0)
        + estimate_messages(messages)
        + estimate_tool_specs(tools)
        + 16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estimates_ascii_and_cjk() {
        assert!(estimate_tokens("hello world") >= 3);
        assert!(estimate_tokens("你好世界") >= 4);
        assert!(estimate_tokens("") == 0);
        assert!(estimate_tokens("你好世界") <= estimate_tokens("你好世界你好世界"));
    }

    #[test]
    fn counts_tool_calls() {
        let mut message = Message::user("do it");
        message.tool_calls = vec![crate::session::ToolCall {
            id: "call_1".to_string(),
            name: "run_command".to_string(),
            arguments: r#"{"command":"ls -la"}"#.to_string(),
        }];
        assert!(estimate_message(&message) > estimate_message(&Message::user("do it")));
    }
}

