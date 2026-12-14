use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{json, Value};
use tokio::sync::RwLock;

use crate::client::{rpc_error, Transport};
use crate::{McpError, Result, PROTOCOL_VERSION};

#[derive(Clone, Debug)]
pub struct HttpConfig {
    pub url: String,
    pub headers: HashMap<String, String>,
    pub timeout: Duration,
}

pub(crate) struct HttpTransport {
    http: reqwest::Client,
    url: String,
    headers: HashMap<String, String>,
    session: RwLock<Option<String>>,
    next_id: AtomicU64,
    timeout: Duration,
}

impl HttpTransport {
    pub(crate) fn new(config: HttpConfig) -> Result<Self> {
        if !config.url.starts_with("http://") && !config.url.starts_with("https://") {
            return Err(McpError::Unavailable(
                "MCP HTTP URL 必须以 http:// 或 https:// 开头".to_string(),
            ));
        }
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .timeout(config.timeout + Duration::from_secs(5))
            .build()
            .map_err(|error| McpError::Http(error.to_string()))?;
        Ok(Self {
            http,
            url: config.url,
            headers: config.headers,
            session: RwLock::new(None),
            next_id: AtomicU64::new(1),
            timeout: config.timeout.max(Duration::from_secs(1)),
        })
    }

    async fn post(&self, body: &Value) -> Result<String> {
        let mut request = self
            .http
            .post(&self.url)
            .header("content-type", "application/json")
            .header("accept", "application/json, text/event-stream")
            .header("mcp-protocol-version", PROTOCOL_VERSION)
            .json(body);
        for (key, value) in &self.headers {
            request = request.header(key, value);
        }
        if let Some(session) = self.session.read().await.as_ref() {
            request = request.header("mcp-session-id", session);
        }
        let response = request
            .send()
            .await
            .map_err(|error| McpError::Http(error.to_string()))?;
        if let Some(session) = response.headers().get("mcp-session-id") {
            if let Ok(session) = session.to_str() {
                *self.session.write().await = Some(session.to_string());
            }
        }
        let status = response.status();
        let content_type = response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .unwrap_or("")
            .to_string();
        let text = response
            .text()
            .await
            .map_err(|error| McpError::Http(error.to_string()))?;
        if status.as_u16() == 202 || status.as_u16() == 204 {
            return Ok(String::new());
        }
        if !status.is_success() {
            return Err(McpError::Http(format!(
                "HTTP {}: {}",
                status.as_u16(),
                text.chars().take(500).collect::<String>()
            )));
        }
        if content_type.contains("text/event-stream") {
            Ok(text)
        } else {
            Ok(text)
        }
    }
}

#[async_trait]
impl Transport for HttpTransport {
    async fn request(&self, method: &str, params: Value) -> Result<Value> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let body = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        let text = tokio::time::timeout(self.timeout + Duration::from_secs(5), self.post(&body))
            .await
            .map_err(|_| McpError::Timeout)??;
        find_response(&text, id)
    }

    async fn notify(&self, method: &str, params: Value) -> Result<()> {
        let body = json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        });
        self.post(&body).await?;
        Ok(())
    }
}

fn find_response(text: &str, id: u64) -> Result<Value> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(McpError::Protocol("MCP HTTP 服务器无响应".to_string()));
    }
    let payloads: Vec<String> = if trimmed.contains("data:") {
        parse_sse_events(trimmed)
    } else {
        vec![trimmed.to_string()]
    };
    for payload in payloads {
        let Ok(value) = serde_json::from_str::<Value>(&payload) else {
            continue;
        };
        let values: Vec<&Value> = match value.as_array() {
            Some(items) => items.iter().collect(),
            None => vec![&value],
        };
        for value in values {
            if value.get("id").and_then(Value::as_u64) != Some(id) {
                continue;
            }
            if value.get("error").is_some() {
                return Err(rpc_error(value));
            }
            return Ok(value.get("result").cloned().unwrap_or(Value::Null));
        }
    }
    Err(McpError::Protocol(
        "MCP HTTP 响应中没有匹配的 JSON-RPC 结果".to_string(),
    ))
}

pub(crate) fn parse_sse_events(text: &str) -> Vec<String> {
    let mut events = Vec::new();
    let mut data = Vec::new();
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if line.is_empty() {
            if !data.is_empty() {
                events.push(data.join("\n"));
                data.clear();
            }
        } else if let Some(rest) = line.strip_prefix("data:") {
            data.push(rest.trim_start().to_string());
        }
    }
    if !data.is_empty() {
        events.push(data.join("\n"));
    }
    events
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sse_payloads() {
        let text = "event: message\ndata: {\"id\":1,\"result\":{\"ok\":true}}\n\ndata: {\"method\":\"notifications/progress\"}\n\n";
        let events = parse_sse_events(text);
        assert_eq!(events.len(), 2);
        let value = find_response(text, 1).unwrap();
        assert_eq!(value["ok"], true);
    }
}

