use std::time::Duration;

use futures_util::future::BoxFuture;
use futures_util::stream::BoxStream;
use futures_util::StreamExt;
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::error::{Error, Result};
use crate::llm::sse::{parse_chunk, SseParser};
use crate::llm::{ChatRequest, Completion, LlmClient, StreamEvent, ToolSpec, Usage};

const OPENCODE_SESSION_HEADER: &str = "x-opencode-session";

/// Returns the `x-opencode-session` value for OpenCode Go/Console gateways
/// (`opencode.ai`). Other providers never receive this header.
///
/// The conversation session ID keeps routing and prompt caching stable. When
/// a request has no conversation (for example `GET /models`), a per-client
/// fallback UUID is used so the header is still present.
fn opencode_session_value<'a>(
    base_url: &str,
    session_id: Option<&'a str>,
    fallback_session_id: &'a str,
) -> Option<&'a str> {
    let host = reqwest::Url::parse(base_url)
        .ok()?
        .host_str()?
        .to_ascii_lowercase();
    let is_opencode = host == "opencode.ai" || host.ends_with(".opencode.ai");
    if !is_opencode {
        return None;
    }
    let session_id = session_id.map(str::trim).filter(|value| !value.is_empty());
    Some(session_id.unwrap_or(fallback_session_id))
}

#[derive(Clone)]
pub struct OpenAiClient {
    http: reqwest::Client,
    base_url: String,
    api_key: String,
    /// Session identifier for gateways that require `x-opencode-session` on
    /// requests that have no conversation associated with them.
    fallback_session_id: String,
}

impl OpenAiClient {
    pub fn new(base_url: &str) -> Result<Self> {
        let http = reqwest::Client::builder()
            .user_agent("MinAgent/0.1")
            .connect_timeout(Duration::from_secs(30))
            .timeout(Duration::from_secs(600))
            .build()
            .map_err(|error| Error::Config(format!("创建 HTTP 客户端失败: {error}")))?;
        Ok(Self {
            http,
            base_url: base_url.trim().trim_end_matches('/').to_string(),
            api_key: String::new(),
            fallback_session_id: Uuid::new_v4().to_string(),
        })
    }

    fn apply_opencode_session(
        &self,
        builder: reqwest::RequestBuilder,
        session_id: Option<&str>,
    ) -> reqwest::RequestBuilder {
        match opencode_session_value(
            &self.base_url,
            session_id,
            &self.fallback_session_id,
        ) {
            Some(value) => builder.header(OPENCODE_SESSION_HEADER, value),
            None => builder,
        }
    }

    fn chat_request(
        &self,
        body: &Value,
        session_id: Option<&str>,
    ) -> reqwest::RequestBuilder {
        let builder = self
            .http
            .post(format!("{}/chat/completions", self.base_url))
            .bearer_auth(&self.api_key);
        self.apply_opencode_session(builder, session_id).json(body)
    }

    pub fn with_api_key(self, api_key: impl Into<String>) -> Self {
        Self {
            api_key: api_key.into(),
            ..self
        }
    }

    pub async fn list_models(&self) -> Result<Vec<String>> {
        if self.api_key.is_empty() {
            return Err(Error::Config("未配置 API Key".to_string()));
        }
        let response = self
            .apply_opencode_session(
                self.http
                    .get(format!("{}/models", self.base_url))
                    .bearer_auth(&self.api_key),
                None,
            )
            .send()
            .await?;
        if !response.status().is_success() {
            let status = response.status().as_u16();
            let body = response.text().await.unwrap_or_default();
            return Err(Error::Api {
                status,
                message: truncate_chars(&body, 500),
            });
        }
        let value: Value = response.json().await?;
        let mut models: Vec<String> = value
            .get("data")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.get("id").and_then(Value::as_str).map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        models.sort();
        models.dedup();
        Ok(models)
    }

    fn body(&self, request: &ChatRequest, stream: bool) -> Result<Value> {
        let mut body = json!({
            "model": request.model,
            "messages": request.messages,
            "temperature": request.temperature,
            "stream": stream,
        });
        if request.max_tokens > 0 {
            body["max_tokens"] = json!(request.max_tokens);
        }
        if !request.tools.is_empty() {
            let tools: Vec<Value> = request
                .tools
                .iter()
                .map(tool_json)
                .collect();
            body["tools"] = Value::Array(tools);
            body["tool_choice"] = json!("auto");
        }
        if stream && request.include_usage {
            body["stream_options"] = json!({ "include_usage": true });
        }
        if let Some(extra) = &request.extra_body {
            if let Some(object) = extra.as_object() {
                for (key, value) in object {
                    if matches!(
                        key.as_str(),
                        "model"
                            | "messages"
                            | "stream"
                            | "tools"
                            | "tool_choice"
                            | "stream_options"
                    ) {
                        continue;
                    }
                    body[key] = value.clone();
                }
            }
        }
        if let Some(effort) = &request.reasoning_effort {
            if !effort.trim().is_empty() {
                body["reasoning_effort"] = json!(effort.trim());
            }
        }
        Ok(body)
    }
}

fn tool_json(tool: &ToolSpec) -> Value {
    json!({
        "type": "function",
        "function": {
            "name": tool.name,
            "description": tool.description,
            "parameters": tool.parameters,
        }
    })
}

fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        let mut truncated: String = text.chars().take(max).collect();
        truncated.push('…');
        truncated
    }
}

fn parse_completion(value: &Value) -> Completion {
    let message = value
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|choices| choices.first())
        .and_then(|choice| choice.get("message"));
    let content = message
        .and_then(|message| message.get("content"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let usage = value.get("usage").and_then(|usage| {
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
            reasoning_tokens: 0,
        })
    });
    Completion { content, usage }
}

impl LlmClient for OpenAiClient {
    fn stream(
        &self,
        request: ChatRequest,
        cancel: CancellationToken,
    ) -> BoxStream<'static, Result<StreamEvent>> {
        let client = self.clone();
        let body = match client.body(&request, true) {
            Ok(body) => body,
            Err(error) => return Box::pin(futures_util::stream::once(async move { Err(error) })),
        };
        let session_id = request.session_id.clone();
        Box::pin(async_stream::try_stream! {
            if client.api_key.is_empty() {
                Err(Error::Config("未配置 API Key，请在设置中填写".to_string()))?;
            }
            let response = client
                .chat_request(&body, session_id.as_deref())
                .send()
                .await?;
            let status = response.status();
            let mut bytes = response.bytes_stream();
            if !status.is_success() {
                let mut text = String::new();
                while let Some(chunk) = bytes.next().await {
                    let chunk = chunk?;
                    text.push_str(&String::from_utf8_lossy(&chunk));
                    if text.len() > 2000 {
                        break;
                    }
                }
                Err(Error::Api { status: status.as_u16(), message: truncate_chars(&text, 500) })?;
            }
            let mut parser = SseParser::new();
            while let Some(chunk) = bytes.next().await {
                if cancel.is_cancelled() {
                    Err(Error::Canceled)?;
                }
                let chunk = chunk?;
                for data in parser.push(&chunk) {
                    if data.trim() == "[DONE]" {
                        yield StreamEvent::Done;
                        return;
                    }
                    for event in parse_chunk(&data)? {
                        yield event;
                    }
                }
            }
        })
    }

    fn complete(&self, request: ChatRequest) -> BoxFuture<'static, Result<Completion>> {
        let client = self.clone();
        Box::pin(async move {
            let body = client.body(&request, false)?;
            if client.api_key.is_empty() {
                return Err(Error::Config("未配置 API Key".to_string()));
            }
            let response = client
                .chat_request(&body, request.session_id.as_deref())
                .send()
                .await?;
            if !response.status().is_success() {
                let status = response.status().as_u16();
                let text = response.text().await.unwrap_or_default();
                return Err(Error::Api { status, message: truncate_chars(&text, 500) });
            }
            let value: Value = response.json().await?;
            Ok(parse_completion(&value))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::{ApiContentPart, ApiMessage};

    fn request(tools: Vec<ToolSpec>) -> ChatRequest {
        ChatRequest {
            model: "test-model".to_string(),
            messages: vec![ApiMessage::user("hi")],
            tools,
            temperature: 0.2,
            max_tokens: 100,
            reasoning_effort: Some("low".to_string()),
            extra_body: Some(json!({"enable_thinking": true})),
            include_usage: true,
            session_id: Some("session-test".to_string()),
        }
    }

    #[test]
    fn opencode_session_header_uses_conversation_id() {
        assert_eq!(
            opencode_session_value(
                "https://opencode.ai/zen/go/v1",
                Some("uuid-1"),
                "fallback"
            ),
            Some("uuid-1")
        );
        assert_eq!(
            opencode_session_value(
                "https://opencode.ai/inference/go/openai/v1",
                None,
                "fallback"
            ),
            Some("fallback")
        );
        assert_eq!(
            opencode_session_value("https://api.openai.com/v1", Some("uuid-1"), "fallback"),
            None
        );
    }

    #[test]
    fn opencode_session_header_is_attached_to_opencode_requests_only() {
        let client = OpenAiClient::new("https://opencode.ai/zen/go/v1").unwrap();
        let request = client
            .apply_opencode_session(
                client
                    .http
                    .post("https://opencode.ai/zen/go/v1/chat/completions"),
                Some("conv-123"),
            )
            .build()
            .unwrap();
        assert_eq!(
            request
                .headers()
                .get("x-opencode-session")
                .and_then(|value| value.to_str().ok()),
            Some("conv-123")
        );

        let other = OpenAiClient::new("https://api.openai.com/v1").unwrap();
        let request = other
            .apply_opencode_session(
                other
                    .http
                    .post("https://api.openai.com/v1/chat/completions"),
                Some("conv-123"),
            )
            .build()
            .unwrap();
        assert!(request.headers().get("x-opencode-session").is_none());
    }

    #[test]
    fn builds_request_body() {
        let client = OpenAiClient::new("https://api.openai.com/v1").unwrap();
        let body = client
            .body(
                &request(vec![ToolSpec {
                    name: "echo".to_string(),
                    description: "echo".to_string(),
                    parameters: json!({"type": "object"}),
                }]),
                true,
            )
            .unwrap();
        assert_eq!(body["stream"], true);
        assert_eq!(body["stream_options"]["include_usage"], true);
        assert_eq!(body["tools"][0]["function"]["name"], "echo");
        assert_eq!(body["reasoning_effort"], "low");
        assert_eq!(body["enable_thinking"], true);
        assert_eq!(body["max_tokens"], 100);
    }

    #[test]
    fn explicit_reasoning_and_shape_fields_override_extra_body() {
        let client = OpenAiClient::new("https://api.openai.com/v1").unwrap();
        let mut request = request(Vec::new());
        request.extra_body = Some(json!({
            "reasoning_effort": "high",
            "model": "injected",
            "stream": false,
            "messages": [],
            "temperature": 0.9
        }));
        let body = client.body(&request, true).unwrap();
        assert_eq!(body["reasoning_effort"], "low");
        assert_eq!(body["model"], "test-model");
        assert_eq!(body["stream"], true);
        assert_eq!(body["temperature"], 0.9);
        assert_eq!(body["messages"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn unspecified_reasoning_allows_extra_body_default() {
        let client = OpenAiClient::new("https://api.openai.com/v1").unwrap();
        let mut request = request(Vec::new());
        request.reasoning_effort = None;
        request.extra_body = Some(json!({"reasoning_effort": "high"}));
        let body = client.body(&request, false).unwrap();
        assert_eq!(body["reasoning_effort"], "high");
    }

    #[test]
    fn parses_non_stream_completion() {
        let value = json!({
            "choices": [{"message": {"content": "summary"}}],
            "usage": {"prompt_tokens": 3, "completion_tokens": 2, "total_tokens": 5}
        });
        let completion = parse_completion(&value);
        assert_eq!(completion.content, "summary");
        assert_eq!(completion.usage.unwrap().total_tokens, 5);
    }

    #[test]
    fn serializes_inline_image_content_parts() {
        let client = OpenAiClient::new("https://api.openai.com/v1").unwrap();
        let mut request = request(Vec::new());
        request.messages = vec![ApiMessage::user(vec![
            ApiContentPart::text("看图"),
            ApiContentPart::image_url("data:image/png;base64,AAAA"),
        ])];
        let body = client.body(&request, true).unwrap();
        let content = &body["messages"][0]["content"];
        assert_eq!(content[0]["type"], "text");
        assert_eq!(content[0]["text"], "看图");
        assert_eq!(content[1]["type"], "image_url");
        assert_eq!(content[1]["image_url"]["url"], "data:image/png;base64,AAAA");
    }
}
