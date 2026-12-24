use serde_json::Value;

use crate::attachment::can_inline_image;
use crate::llm::ToolSpec;
use crate::session::{Message, Role};

/// Rough token cost of one inline image. Actual image tokens depend on the
/// provider and image dimensions; this keeps compaction thresholds conservative.
pub const IMAGE_INPUT_TOKEN_ESTIMATE: usize = 1_024;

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

pub fn estimate_message_for_model(message: &Message, supports_images: bool) -> usize {
    let mut tokens = estimate_message(message);
    if supports_images && matches!(message.role, Role::User | Role::Tool) {
        let images = message
            .attachments
            .iter()
            .filter(|attachment| can_inline_image(attachment))
            .count();
        tokens += images * IMAGE_INPUT_TOKEN_ESTIMATE;
    }
    tokens
}

pub fn estimate_messages(messages: &[Message]) -> usize {
    messages.iter().map(estimate_message).sum()
}

pub fn estimate_messages_for_model(messages: &[Message], supports_images: bool) -> usize {
    messages
        .iter()
        .map(|message| estimate_message_for_model(message, supports_images))
        .sum()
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
    supports_images: bool,
) -> usize {
    estimate_tokens(system)
        + summary.map(estimate_tokens).unwrap_or(0)
        + estimate_messages_for_model(messages, supports_images)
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

    #[test]
    fn counts_inline_image_tokens_only_when_images_are_supported() {
        let mut message = Message::user("看图");
        message.attachments.push(crate::attachment::Attachment {
            id: "1".to_string(),
            name: "shot.png".to_string(),
            path: "/tmp/shot.png".to_string(),
            mime: "image/png".to_string(),
            size: 1024,
            kind: "image".to_string(),
        });
        let base = estimate_message(&message);
        assert_eq!(
            estimate_message_for_model(&message, true),
            base + IMAGE_INPUT_TOKEN_ESTIMATE
        );
        assert_eq!(estimate_message_for_model(&message, false), base);
    }
}
