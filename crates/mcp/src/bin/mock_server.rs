//! Tiny MCP stdio server used by integration tests.
use std::io::{BufRead, Write};

use serde_json::{json, Value};

fn main() {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let Ok(value) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let Some(id) = value.get("id").cloned() else {
            continue;
        };
        let method = value.get("method").and_then(Value::as_str).unwrap_or("");
        let result = match method {
            "initialize" => json!({
                "protocolVersion": "2024-11-05",
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "mock", "version": "0.1.0" }
            }),
            "tools/list" => json!({
                "tools": [
                    { "name": "echo", "description": "echo text", "inputSchema": {
                        "type": "object", "properties": { "text": { "type": "string" } },
                        "required": ["text"] } },
                    { "name": "fail", "description": "always fails", "inputSchema": {
                        "type": "object", "properties": {} } }
                ]
            }),
            "tools/call" => {
                let tool = value["params"]["name"].as_str().unwrap_or("");
                if tool == "echo" {
                    let text = value["params"]["arguments"]["text"].as_str().unwrap_or("");
                    json!({ "content": [{ "type": "text", "text": format!("echo:{text}") }] })
                } else {
                    json!({ "content": [{ "type": "text", "text": "boom" }], "isError": true })
                }
            }
            _ => {
                let reply = json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": "unknown" } });
                let _ = writeln!(stdout, "{reply}");
                let _ = stdout.flush();
                continue;
            }
        };
        let reply = json!({ "jsonrpc": "2.0", "id": id, "result": result });
        let _ = writeln!(stdout, "{reply}");
        let _ = stdout.flush();
    }
}

