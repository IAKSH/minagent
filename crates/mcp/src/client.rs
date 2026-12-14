use std::sync::Arc;

use async_trait::async_trait;
use serde::Serialize;
use serde_json::{json, Value};

use crate::http::{HttpConfig, HttpTransport};
use crate::stdio::{StdioConfig, StdioTransport};
use crate::{McpError, Result, PROTOCOL_VERSION};

#[derive(Clone, Debug, Serialize)]
pub struct McpToolDef {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
}

#[derive(Clone, Debug)]
pub struct McpCallResult {
    pub content: String,
    pub is_error: bool,
}

#[async_trait]
pub(crate) trait Transport: Send + Sync {
    async fn request(&self, method: &str, params: Value) -> Result<Value>;
    async fn notify(&self, method: &str, params: Value) -> Result<()>;
}

pub struct McpClient {
    transport: Arc<dyn Transport>,
    server_info: Value,
}

impl McpClient {
    pub async fn connect_stdio(config: StdioConfig) -> Result<Self> {
        let transport: Arc<dyn Transport> = Arc::new(StdioTransport::connect(config)?);
        Self::handshake(transport).await
    }

    pub async fn connect_http(config: HttpConfig) -> Result<Self> {
        let transport: Arc<dyn Transport> = Arc::new(HttpTransport::new(config)?);
        Self::handshake(transport).await
    }

    async fn handshake(transport: Arc<dyn Transport>) -> Result<Self> {
        let server_info = transport
            .request(
                "initialize",
                json!({
                    "protocolVersion": PROTOCOL_VERSION,
                    "capabilities": {},
                    "clientInfo": {
                        "name": "MinAgent",
                        "version": env!("CARGO_PKG_VERSION"),
                    }
                }),
            )
            .await?;
        transport
            .notify("notifications/initialized", json!({}))
            .await?;
        Ok(Self {
            transport,
            server_info,
        })
    }

    pub fn server_info(&self) -> &Value {
        &self.server_info
    }

    pub async fn list_tools(&self) -> Result<Vec<McpToolDef>> {
        let mut tools = Vec::new();
        let mut cursor: Option<String> = None;
        for _ in 0..20 {
            let params = match &cursor {
                Some(cursor) => json!({ "cursor": cursor }),
                None => json!({}),
            };
            let value = self.transport.request("tools/list", params).await?;
            if let Some(items) = value.get("tools").and_then(Value::as_array) {
                for item in items {
                    if let Some(tool) = parse_tool(item) {
                        tools.push(tool);
                    }
                    if tools.len() >= 200 {
                        return Ok(tools);
                    }
                }
            }
            cursor = value
                .get("nextCursor")
                .and_then(Value::as_str)
                .map(str::to_string);
            if cursor.is_none() {
                break;
            }
        }
        Ok(tools)
    }

    pub async fn call_tool(&self, name: &str, arguments: Value) -> Result<McpCallResult> {
        let value = self
            .transport
            .request(
                "tools/call",
                json!({ "name": name, "arguments": arguments }),
            )
            .await?;
        Ok(parse_call_result(&value))
    }
}

fn parse_tool(value: &Value) -> Option<McpToolDef> {
    let name = value.get("name").and_then(Value::as_str)?.trim();
    if name.is_empty() {
        return None;
    }
    let description = value
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or("")
        .chars()
        .take(1000)
        .collect::<String>();
    let mut schema = value
        .get("inputSchema")
        .cloned()
        .unwrap_or_else(|| json!({ "type": "object", "properties": {} }));
    if !schema.is_object() {
        schema = json!({ "type": "object", "properties": {} });
    }
    if schema.get("type").is_none() {
        if let Some(object) = schema.as_object_mut() {
            object.insert("type".to_string(), json!("object"));
        }
    }
    Some(McpToolDef {
        name: name.to_string(),
        description,
        input_schema: schema,
    })
}

fn parse_call_result(value: &Value) -> McpCallResult {
    let is_error = value
        .get("isError")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let mut parts = Vec::new();
    if let Some(content) = value.get("content").and_then(Value::as_array) {
        for item in content {
            parts.push(flatten_content(item));
        }
    }
    if parts.is_empty() {
        if let Some(structured) = value.get("structuredContent") {
            if !structured.is_null() {
                parts.push(
                    serde_json::to_string_pretty(structured)
                        .unwrap_or_else(|_| structured.to_string()),
                );
            }
        }
    }
    let content = parts
        .into_iter()
        .filter(|part| !part.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    McpCallResult {
        content: if content.is_empty() {
            "（MCP 工具无文本输出）".to_string()
        } else {
            content
        },
        is_error,
    }
}

fn flatten_content(value: &Value) -> String {
    let kind = value.get("type").and_then(Value::as_str).unwrap_or("");
    match kind {
        "text" => value
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        "image" | "audio" => format!(
            "[{kind}: {}]",
            value
                .get("mimeType")
                .and_then(Value::as_str)
                .unwrap_or("unknown")
        ),
        "resource" => {
            let resource = value.get("resource").unwrap_or(&Value::Null);
            let uri = resource.get("uri").and_then(Value::as_str).unwrap_or("");
            let text = resource.get("text").and_then(Value::as_str).unwrap_or("");
            if text.is_empty() {
                format!("[resource: {uri}]")
            } else {
                format!("[resource: {uri}]\n{text}")
            }
        }
        _ => serde_json::to_string(value).unwrap_or_default(),
    }
}

pub(crate) fn rpc_error(value: &Value) -> McpError {
    let error = value.get("error").unwrap_or(&Value::Null);
    let code = error.get("code").and_then(Value::as_i64).unwrap_or(0);
    let message = error
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("未知错误")
        .to_string();
    McpError::Rpc { code, message }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tool_schema() {
        let tool = parse_tool(&json!({
            "name": "search",
            "description": "search things",
            "inputSchema": {"properties": {"q": {"type": "string"}}}
        }))
        .unwrap();
        assert_eq!(tool.name, "search");
        assert_eq!(tool.input_schema["type"], "object");
    }

    #[test]
    fn flattens_call_content() {
        let result = parse_call_result(&json!({
            "content": [
                {"type": "text", "text": "hello"},
                {"type": "resource", "resource": {"uri": "file:///a", "text": "body"}},
                {"type": "image", "mimeType": "image/png"}
            ],
            "isError": false
        }));
        assert!(result.content.contains("hello"));
        assert!(result.content.contains("file:///a"));
        assert!(result.content.contains("[image: image/png]"));
        assert!(!result.is_error);
    }

    #[test]
    fn maps_rpc_errors() {
        let error = rpc_error(&json!({"error": {"code": -32601, "message": "nope"}}));
        assert!(matches!(error, McpError::Rpc { code: -32601, .. }));
    }
}

