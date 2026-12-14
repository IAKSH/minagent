use minagent_mcp::{McpClient, StdioConfig};
use std::collections::HashMap;
use std::time::Duration;

#[tokio::test]
async fn connects_and_calls_tools() {
    let binary = env!("CARGO_BIN_EXE_mock_mcp_server");
    let client = McpClient::connect_stdio(StdioConfig {
        command: binary.to_string(),
        args: Vec::new(),
        env: HashMap::new(),
        cwd: None,
        timeout: Duration::from_secs(5),
    })
    .await
    .expect("connect");

    assert_eq!(client.server_info()["serverInfo"]["name"], "mock");
    let tools = client.list_tools().await.expect("tools");
    assert_eq!(tools.len(), 2);
    assert_eq!(tools[0].name, "echo");

    let result = client
        .call_tool("echo", serde_json::json!({ "text": "hi" }))
        .await
        .expect("call");
    assert!(result.content.contains("echo:hi"));

    let failed = client
        .call_tool("fail", serde_json::json!({}))
        .await
        .expect("call fail");
    assert!(failed.is_error);
    assert!(failed.content.contains("boom"));
}

