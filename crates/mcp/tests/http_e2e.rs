use std::collections::HashMap;
use std::time::Duration;

use minagent_mcp::{HttpConfig, McpClient};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

async fn read_request(socket: &mut TcpStream) -> String {
    let mut data = Vec::new();
    let mut buffer = [0u8; 4096];
    loop {
        let read = match socket.read(&mut buffer).await {
            Ok(read) => read,
            Err(_) => break,
        };
        if read == 0 {
            break;
        }
        data.extend_from_slice(&buffer[..read]);
        if let Some(position) = data.windows(4).position(|window| window == b"\r\n\r\n") {
            let headers = String::from_utf8_lossy(&data[..position]).to_string();
            let length = headers
                .lines()
                .find_map(|line| {
                    let (key, value) = line.split_once(':')?;
                    key.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().ok())
                        .flatten()
                })
                .unwrap_or(0);
            if data.len() >= position + 4 + length {
                return String::from_utf8_lossy(&data[position + 4..position + 4 + length])
                    .to_string();
            }
        }
    }
    String::new()
}

#[tokio::test]
async fn http_transport_lists_tools() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        for _ in 0..3 {
            let (mut socket, _) = listener.accept().await.unwrap();
            let body = read_request(&mut socket).await;
            let request: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
            let method = request["method"].as_str().unwrap_or("");
            let id = request["id"].as_u64();
            let (status, session, payload) = match method {
                "initialize" => (
                    200,
                    "mcp-session-id: test-session\r\n",
                    json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "protocolVersion": "2024-11-05",
                            "capabilities": {},
                            "serverInfo": { "name": "mock-http" }
                        }
                    }),
                ),
                "notifications/initialized" => (202, "", Value::Null),
                "tools/list" => (
                    200,
                    "",
                    json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "tools": [
                                {
                                    "name": "echo",
                                    "description": "echo",
                                    "inputSchema": { "type": "object", "properties": {} }
                                }
                            ]
                        }
                    }),
                ),
                _ => (
                    200,
                    "",
                    json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": { "code": -32601, "message": "unknown" }
                    }),
                ),
            };
            let text = if payload.is_null() {
                String::new()
            } else {
                payload.to_string()
            };
            let response = format!(
                "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\n{session}Content-Length: {}\r\n\r\n{text}",
                text.len()
            );
            let _ = socket.write_all(response.as_bytes()).await;
        }
    });

    let client = McpClient::connect_http(HttpConfig {
        url: format!("http://{address}/mcp"),
        headers: HashMap::new(),
        timeout: Duration::from_secs(5),
    })
    .await
    .expect("connect http mcp");
    let tools = client.list_tools().await.expect("tools");
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].name, "echo");
    server.abort();
}

