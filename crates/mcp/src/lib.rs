//! Minimal Model Context Protocol (MCP) client.
//!
//! Supports two transports:
//! - `stdio`: spawn a local MCP server process, newline-delimited JSON-RPC.
//! - `http`: Streamable HTTP (POST JSON-RPC, JSON or SSE responses).
//!
//! Only client features needed by MinAgent are implemented: initialize,
//! tools/list, tools/call and notifications.

mod client;
mod http;
mod stdio;

pub use client::{McpCallResult, McpClient, McpToolDef};
pub use http::HttpConfig;
pub use stdio::StdioConfig;

#[derive(Debug, thiserror::Error)]
pub enum McpError {
    #[error("IO 错误: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON 错误: {0}")]
    Json(#[from] serde_json::Error),
    #[error("HTTP 错误: {0}")]
    Http(String),
    #[error("协议错误: {0}")]
    Protocol(String),
    #[error("MCP 请求超时")]
    Timeout,
    #[error("传输不可用: {0}")]
    Unavailable(String),
    #[error("MCP 工具错误: {0}")]
    Tool(String),
    #[error("MCP RPC 错误 ({code}): {message}")]
    Rpc { code: i64, message: String },
}

pub type Result<T> = std::result::Result<T, McpError>;

pub const PROTOCOL_VERSION: &str = "2024-11-05";

