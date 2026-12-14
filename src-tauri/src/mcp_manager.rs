use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use serde::Serialize;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter};

use minagent_core::config::{McpServerConfig, McpTransport};
use minagent_core::llm::ToolSpec;
use minagent_core::tools::{Tool, ToolCtx, ToolOutput};
use minagent_mcp::{HttpConfig, McpClient, McpToolDef, StdioConfig};

use crate::events;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum McpStatus {
    Disabled,
    Connecting,
    Ready,
    Error,
}

#[derive(Clone, Debug, Serialize)]
pub struct McpToolInfo {
    pub name: String,
    pub description: String,
    pub llm_name: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct McpServerInfo {
    #[serde(flatten)]
    pub config: McpServerConfig,
    pub status: McpStatus,
    pub error: Option<String>,
    pub tools: Vec<McpToolInfo>,
}

struct LoadedServer {
    config: McpServerConfig,
    client: Option<Arc<McpClient>>,
    tools: Vec<McpToolDef>,
    status: McpStatus,
    error: Option<String>,
}

pub struct McpManager {
    app: AppHandle,
    servers: Mutex<HashMap<String, LoadedServer>>,
    sync_lock: tokio::sync::Mutex<()>,
}

impl McpManager {
    pub fn new(app: AppHandle) -> Self {
        Self {
            app,
            servers: Mutex::new(HashMap::new()),
            sync_lock: tokio::sync::Mutex::new(()),
        }
    }

    pub async fn load_all(self: &Arc<Self>, configs: Vec<McpServerConfig>) {
        self.sync(configs).await;
    }

    pub async fn reload(self: &Arc<Self>, configs: Vec<McpServerConfig>) {
        if let Ok(mut servers) = self.servers.lock() {
            servers.clear();
        }
        self.sync(configs).await;
    }

    pub async fn sync(self: &Arc<Self>, configs: Vec<McpServerConfig>) {
        let _guard = self.sync_lock.lock().await;
        let existing = self
            .servers
            .lock()
            .map(|servers| {
                servers
                    .iter()
                    .map(|(id, server)| (id.clone(), server.config.clone()))
                    .collect::<HashMap<_, _>>()
            })
            .unwrap_or_default();

        let mut next: HashMap<String, LoadedServer> = HashMap::new();
        let mut pending: Vec<McpServerConfig> = Vec::new();
        for config in configs {
            let mut config = config;
            config.id = config.id.trim().to_string();
            if config.id.is_empty() {
                continue;
            }
            if !config.enabled {
                next.insert(
                    config.id.clone(),
                    LoadedServer {
                        config,
                        client: None,
                        tools: Vec::new(),
                        status: McpStatus::Disabled,
                        error: None,
                    },
                );
                continue;
            }
            let unchanged = existing.get(&config.id) == Some(&config);
            if unchanged {
                if let Ok(servers) = self.servers.lock() {
                    if let Some(previous) = servers.get(&config.id) {
                        if previous.status == McpStatus::Ready {
                            next.insert(
                                config.id.clone(),
                                LoadedServer {
                                    config,
                                    client: previous.client.clone(),
                                    tools: previous.tools.clone(),
                                    status: McpStatus::Ready,
                                    error: None,
                                },
                            );
                            continue;
                        }
                    }
                }
            }
            next.insert(
                config.id.clone(),
                LoadedServer {
                    config: config.clone(),
                    client: None,
                    tools: Vec::new(),
                    status: McpStatus::Connecting,
                    error: None,
                },
            );
            pending.push(config);
        }

        if let Ok(mut servers) = self.servers.lock() {
            *servers = next;
        }
        for config in &pending {
            self.emit_status(&config.id);
        }
        for config in pending {
            let outcome = connect(&config).await;
            if let Ok(mut servers) = self.servers.lock() {
                if let Some(server) = servers.get_mut(&config.id) {
                    match outcome {
                        Ok((client, tools)) => {
                            server.client = Some(Arc::new(client));
                            server.tools = tools;
                            server.status = McpStatus::Ready;
                            server.error = None;
                        }
                        Err(error) => {
                            server.client = None;
                            server.tools.clear();
                            server.status = McpStatus::Error;
                            server.error = Some(error.to_string());
                        }
                    }
                }
            }
            self.emit_status(&config.id);
        }
    }

    pub fn list(&self) -> Vec<McpServerInfo> {
        let servers = match self.servers.lock() {
            Ok(servers) => servers,
            Err(_) => return Vec::new(),
        };
        let names = assign_names(&servers);
        let mut infos: Vec<McpServerInfo> = servers
            .values()
            .map(|server| McpServerInfo {
                config: server.config.clone(),
                status: server.status,
                error: server.error.clone(),
                tools: server
                    .tools
                    .iter()
                    .map(|tool| McpToolInfo {
                        name: tool.name.clone(),
                        description: tool.description.clone(),
                        llm_name: names
                            .get(&(server.config.id.clone(), tool.name.clone()))
                            .cloned()
                            .unwrap_or_else(|| fallback_llm_name(&server.config.id, &tool.name)),
                    })
                    .collect(),
            })
            .collect();
        infos.sort_by(|a, b| a.config.name.cmp(&b.config.name).then(a.config.id.cmp(&b.config.id)));
        infos
    }

    pub fn tools(&self) -> Vec<Arc<dyn Tool>> {
        let servers = match self.servers.lock() {
            Ok(servers) => servers,
            Err(_) => return Vec::new(),
        };
        let names = assign_names(&servers);
        let mut tools: Vec<Arc<dyn Tool>> = Vec::new();
        for server in servers.values() {
            if server.status != McpStatus::Ready {
                continue;
            }
            let Some(client) = &server.client else { continue };
            for tool in &server.tools {
                let llm_name = names
                    .get(&(server.config.id.clone(), tool.name.clone()))
                    .cloned()
                    .unwrap_or_else(|| fallback_llm_name(&server.config.id, &tool.name));
                tools.push(Arc::new(McpToolAdapter {
                    llm_name,
                    server_id: server.config.id.clone(),
                    server_name: server.config.name.clone(),
                    tool_name: tool.name.clone(),
                    description: tool.description.clone(),
                    parameters: tool.input_schema.clone(),
                    client: client.clone(),
                }));
            }
        }
        tools
    }

    fn emit_status(&self, id: &str) {
        let info = self
            .list()
            .into_iter()
            .find(|server| server.config.id == id);
        let Some(info) = info else { return };
        let _ = self.app.emit(
            events::CHANNEL,
            json!({
                "type": "mcp_status_changed",
                "server_id": info.config.id,
                "status": info.status,
                "error": info.error,
            }),
        );
    }
}

async fn connect(config: &McpServerConfig) -> minagent_mcp::Result<(McpClient, Vec<McpToolDef>)> {
    let timeout = Duration::from_millis(config.timeout_ms.max(1000));
    let client = match config.transport {
        McpTransport::Stdio => {
            McpClient::connect_stdio(StdioConfig {
                command: config.command.clone().unwrap_or_default(),
                args: config.args.clone(),
                env: config
                    .env
                    .iter()
                    .map(|(key, value)| (key.clone(), value.clone()))
                    .collect(),
                cwd: config.cwd.as_ref().map(PathBuf::from),
                timeout,
            })
            .await?
        }
        McpTransport::Http => {
            McpClient::connect_http(HttpConfig {
                url: config.url.clone().unwrap_or_default(),
                headers: config
                    .headers
                    .iter()
                    .map(|(key, value)| (key.clone(), value.clone()))
                    .collect(),
                timeout,
            })
            .await?
        }
    };
    let tools = client.list_tools().await?;
    Ok((client, tools))
}

fn assign_names(
    servers: &HashMap<String, LoadedServer>,
) -> HashMap<(String, String), String> {
    let mut entries: Vec<(String, String)> = servers
        .values()
        .filter(|server| server.status == McpStatus::Ready)
        .flat_map(|server| {
            server
                .tools
                .iter()
                .map(|tool| (server.config.id.clone(), tool.name.clone()))
        })
        .collect();
    entries.sort();
    let mut used = HashSet::new();
    let mut names = HashMap::new();
    for (server_id, tool_name) in entries {
        let base = fallback_llm_name(&server_id, &tool_name);
        let mut candidate = base.chars().take(64).collect::<String>();
        let mut index = 2;
        while !used.insert(candidate.clone()) {
            let suffix = format!("_{index}");
            let keep = 64usize.saturating_sub(suffix.len());
            candidate = format!(
                "{}{}",
                base.chars().take(keep).collect::<String>(),
                suffix
            );
            index += 1;
        }
        names.insert((server_id, tool_name), candidate);
    }
    names
}

fn fallback_llm_name(server_id: &str, tool_name: &str) -> String {
    let sanitize = |value: &str| -> String {
        value
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '_'
                }
            })
            .take(32)
            .collect()
    };
    let mut name = format!("mcp_{}_{}", sanitize(server_id), sanitize(tool_name));
    name.truncate(64);
    name
}

struct McpToolAdapter {
    llm_name: String,
    server_id: String,
    server_name: String,
    tool_name: String,
    description: String,
    parameters: Value,
    client: Arc<McpClient>,
}

#[async_trait]
impl Tool for McpToolAdapter {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: self.llm_name.clone(),
            description: format!(
                "[MCP {} / {}] {}",
                self.server_name, self.tool_name, self.description
            ),
            parameters: self.parameters.clone(),
        }
    }

    async fn call(&self, args: Value, ctx: &ToolCtx) -> ToolOutput {
        if ctx.cancel.is_cancelled() {
            return ToolOutput::err("MCP 调用已取消");
        }
        match self.client.call_tool(&self.tool_name, args).await {
            Ok(result) if result.is_error => ToolOutput::err(result.content),
            Ok(result) => ToolOutput::ok(result.content),
            Err(error) => ToolOutput::err(format!(
                "MCP 服务器 {} 调用失败: {error}",
                self.server_id
            )),
        }
    }
}

