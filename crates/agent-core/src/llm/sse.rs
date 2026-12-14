use serde_json::Value;

use crate::error::{Error, Result};
use crate::llm::{StreamEvent, Usage};

#[derive(Default)]
pub struct SseParser {
    buffer: Vec<u8>,
    data_lines: Vec<String>,
}

impl SseParser {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feed raw bytes; returns complete SSE data payloads (one per event).
    pub fn push(&mut self, bytes: &[u8]) -> Vec<String> {
        self.buffer.extend_from_slice(bytes);
        let mut events = Vec::new();
        loop {
            let Some(position) = self.buffer.iter().position(|byte| *byte == b'\n') else {
                break;
            };
            let line_bytes: Vec<u8> = self.buffer.drain(..=position).collect();
            let mut line = &line_bytes[..line_bytes.len() - 1];
            if line.last() == Some(&b'\r') {
                line = &line[..line.len() - 1];
            }
            let line = String::from_utf8_lossy(line).to_string();
            if line.is_empty() {
                if !self.data_lines.is_empty() {
                    events.push(self.data_lines.join("\n"));
                    self.data_lines.clear();
                }
            } else if let Some(data) = line.strip_prefix("data:") {
                self.data_lines.push(data.trim_start().to_string());
            }
        }
        events
    }
}

fn parse_usage(value: &Value) -> Option<Usage> {
    let usage = value.get("usage")?;
    if usage.is_null() {
        return None;
    }
    Some(Usage {
        prompt_tokens: usage.get("prompt_tokens").and_then(Value::as_u64).unwrap_or(0) as u32,
        completion_tokens: usage
            .get("completion_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0) as u32,
        total_tokens: usage.get("total_tokens").and_then(Value::as_u64).unwrap_or(0) as u32,
        reasoning_tokens: usage
            .get("completion_tokens_details")
            .and_then(|details| details.get("reasoning_tokens"))
            .and_then(Value::as_u64)
            .unwrap_or(0) as u32,
    })
}

pub fn parse_chunk(data: &str) -> Result<Vec<StreamEvent>> {
    if data.trim() == "[DONE]" {
        return Ok(vec![StreamEvent::Done]);
    }
    let value: Value = serde_json::from_str(data)?;
    if let Some(error) = value.get("error") {
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("未知 API 错误")
            .to_string();
        let status = error.get("code").and_then(Value::as_u64).unwrap_or(0) as u16;
        return Err(Error::Api { status, message });
    }

    let mut events = Vec::new();
    if let Some(usage) = parse_usage(&value) {
        events.push(StreamEvent::Usage(usage));
    }
    let Some(choices) = value.get("choices").and_then(Value::as_array) else {
        return Ok(events);
    };
    for choice in choices {
        let delta = choice.get("delta").unwrap_or(&Value::Null);
        if let Some(text) = delta.get("content").and_then(Value::as_str) {
            if !text.is_empty() {
                events.push(StreamEvent::Text(text.to_string()));
            }
        }
        for key in ["reasoning_content", "reasoning"] {
            if let Some(text) = delta.get(key).and_then(Value::as_str) {
                if !text.is_empty() {
                    events.push(StreamEvent::Reasoning(text.to_string()));
                }
            }
        }
        if let Some(tool_calls) = delta.get("tool_calls").and_then(Value::as_array) {
            for tool_call in tool_calls {
                let index = tool_call.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                let function = tool_call.get("function").unwrap_or(&Value::Null);
                events.push(StreamEvent::ToolCallDelta {
                    index,
                    id: tool_call.get("id").and_then(Value::as_str).map(str::to_string),
                    name: function.get("name").and_then(Value::as_str).map(str::to_string),
                    arguments: function
                        .get("arguments")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                });
            }
        }
        if let Some(reason) = choice.get("finish_reason").and_then(Value::as_str) {
            if !reason.is_empty() {
                events.push(StreamEvent::Finish(reason.to_string()));
            }
        }
    }
    Ok(events)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_chunked_events() {
        let mut parser = SseParser::new();
        let first = parser.push(b"data: {\"choices\":[{\"delta\":{\"cont");
        assert!(first.is_empty());
        let second = parser.push(b"ent\":\"hi\"}}]}\n\ndata: [DONE]\n\n");
        assert_eq!(second.len(), 2);
        assert!(second[0].contains("\"hi\""));
        assert_eq!(second[1], "[DONE]");
    }

    #[test]
    fn handles_crlf_and_comments() {
        let mut parser = SseParser::new();
        let events = parser.push(b": keep-alive\r\ndata: {\"choices\":[]}\r\n\r\n");
        assert_eq!(events, vec!["{\"choices\":[]}".to_string()]);
    }

    #[test]
    fn parses_text_reasoning_and_tool_calls() {
        let data = r#"{"choices":[{"delta":{"content":"hello","reasoning_content":"think","tool_calls":[{"index":0,"id":"call_1","function":{"name":"run","arguments":"{\"a\""}}]},"finish_reason":null}]}"#;
        let events = parse_chunk(data).unwrap();
        assert!(matches!(&events[0], StreamEvent::Text(text) if text == "hello"));
        assert!(matches!(&events[1], StreamEvent::Reasoning(text) if text == "think"));
        assert!(matches!(
            &events[2],
            StreamEvent::ToolCallDelta { index: 0, id: Some(id), name: Some(name), .. }
            if id == "call_1" && name == "run"
        ));
    }

    #[test]
    fn parses_usage() {
        let data = r#"{"choices":[],"usage":{"prompt_tokens":10,"completion_tokens":2,"total_tokens":12}}"#;
        let events = parse_chunk(data).unwrap();
        assert!(matches!(&events[0], StreamEvent::Usage(usage) if usage.total_tokens == 12));
    }
}

