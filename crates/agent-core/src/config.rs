use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{Error, Result};

fn default_base_url() -> String {
    "https://api.openai.com/v1".to_string()
}

fn default_model() -> String {
    "gpt-4o-mini".to_string()
}

fn default_temperature() -> f32 {
    0.7
}

fn default_max_output_tokens() -> u32 {
    4096
}

fn default_context_window() -> u32 {
    128_000
}

fn default_compression_threshold() -> f32 {
    0.8
}

fn default_keep_recent() -> usize {
    8
}

fn default_summary_max_tokens() -> u32 {
    1024
}

fn default_max_iterations() -> usize {
    25
}

fn default_max_tool_output_chars() -> usize {
    20_000
}

fn default_shell_timeout_secs() -> u64 {
    120
}

fn default_plugin_timeout_ms() -> u64 {
    60_000
}

fn default_true() -> bool {
    true
}

fn default_version() -> u32 {
    1
}



#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ProviderConfig {
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    pub temperature: f32,
    pub max_output_tokens: u32,
    pub reasoning_effort: Option<String>,
    pub extra_body: Option<Value>,
    pub include_usage: bool,
}

impl Default for ProviderConfig {
    fn default() -> Self {
        Self {
            base_url: default_base_url(),
            api_key: String::new(),
            model: default_model(),
            temperature: default_temperature(),
            max_output_tokens: default_max_output_tokens(),
            reasoning_effort: None,
            extra_body: None,
            include_usage: default_true(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ContextConfig {
    pub context_window: u32,
    pub compression_threshold: f32,
    pub keep_recent_messages: usize,
    pub summary_max_tokens: u32,
}

impl Default for ContextConfig {
    fn default() -> Self {
        Self {
            context_window: default_context_window(),
            compression_threshold: default_compression_threshold(),
            keep_recent_messages: default_keep_recent(),
            summary_max_tokens: default_summary_max_tokens(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentConfig {
    pub max_iterations: usize,
    pub max_tool_output_chars: usize,
    pub shell_timeout_secs: u64,
    pub plugin_timeout_ms: u64,
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            max_iterations: default_max_iterations(),
            max_tool_output_chars: default_max_tool_output_chars(),
            shell_timeout_secs: default_shell_timeout_secs(),
            plugin_timeout_ms: default_plugin_timeout_ms(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct UiConfig {
    pub show_reasoning: bool,
    pub thinking_tags: bool,
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            show_reasoning: default_true(),
            thinking_tags: default_true(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WebSearchProvider {
    #[default]
    Bing,
    Searxng,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct WebConfig {
    pub enabled: bool,
    pub provider: WebSearchProvider,
    pub searxng_url: String,
    pub max_results: usize,
    pub timeout_secs: u64,
    pub fetch_max_chars: usize,
}

impl Default for WebConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            provider: WebSearchProvider::Bing,
            searxng_url: String::new(),
            max_results: 5,
            timeout_secs: 20,
            fetch_max_chars: 12_000,
        }
    }
}

impl WebConfig {
    pub fn normalize(&mut self) {
        self.searxng_url = self.searxng_url.trim().trim_end_matches('/').to_string();
        self.max_results = self.max_results.clamp(1, 10);
        self.timeout_secs = self.timeout_secs.clamp(5, 120);
        self.fetch_max_chars = self.fetch_max_chars.clamp(1_000, 200_000);
    }

    pub fn validate(&self) -> Result<()> {
        if self.provider == WebSearchProvider::Searxng {
            let url = self.searxng_url.trim();
            if url.is_empty() {
                return Err(Error::Config("SearXNG 地址不能为空".to_string()));
            }
            let parsed = reqwest::Url::parse(url)
                .map_err(|_| Error::Config("SearXNG 地址不是合法 URL".to_string()))?;
            if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
                return Err(Error::Config("SearXNG 地址必须是 http(s) URL".to_string()));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub version: u32,
    pub provider: ProviderConfig,
    pub context: ContextConfig,
    pub agent: AgentConfig,
    pub ui: UiConfig,
    pub skills_disabled: Vec<String>,
    pub plugins_disabled: Vec<String>,
    pub mcp_servers: Vec<McpServerConfig>,
    pub web: WebConfig,
    pub workspace: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: default_version(),
            provider: ProviderConfig::default(),
            context: ContextConfig::default(),
            agent: AgentConfig::default(),
            ui: UiConfig::default(),
            skills_disabled: Vec::new(),
            plugins_disabled: Vec::new(),
            mcp_servers: Vec::new(),
            web: WebConfig::default(),
            workspace: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum McpTransport {
    #[default]
    Stdio,
    Http,
}

fn default_mcp_timeout() -> u64 {
    30_000
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct McpServerConfig {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub transport: McpTransport,
    pub command: Option<String>,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
    pub cwd: Option<String>,
    pub url: Option<String>,
    pub headers: BTreeMap<String, String>,
    pub timeout_ms: u64,
}

impl Default for McpServerConfig {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            enabled: true,
            transport: McpTransport::Stdio,
            command: None,
            args: Vec::new(),
            env: BTreeMap::new(),
            cwd: None,
            url: None,
            headers: BTreeMap::new(),
            timeout_ms: default_mcp_timeout(),
        }
    }
}

pub fn validate_mcp_server(server: &McpServerConfig) -> Result<()> {
    let id = server.id.trim();
    let valid_id = (2..=32).contains(&id.len())
        && id
            .chars()
            .next()
            .map(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
            .unwrap_or(false)
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_');
    if !valid_id {
        return Err(Error::Config(
            "MCP id 必须匹配 [a-z0-9][a-z0-9_-]{1,31}".to_string(),
        ));
    }
    if server.name.trim().is_empty() || server.name.chars().count() > 60 {
        return Err(Error::Config("MCP 名称必须为 1..=60 字符".to_string()));
    }
    match server.transport {
        McpTransport::Stdio => {
            if server
                .command
                .as_deref()
                .map(str::trim)
                .unwrap_or("")
                .is_empty()
            {
                return Err(Error::Config("stdio 传输必须填写 command".to_string()));
            }
        }
        McpTransport::Http => {
            let url = server.url.as_deref().unwrap_or("").trim();
            if !url.starts_with("http://") && !url.starts_with("https://") {
                return Err(Error::Config(
                    "HTTP 传输必须填写 http(s) URL".to_string(),
                ));
            }
        }
    }
    if !(1_000..=600_000).contains(&server.timeout_ms) {
        return Err(Error::Config("MCP timeout_ms 必须在 1000..=600000".to_string()));
    }
    for key in server.env.keys().chain(server.headers.keys()) {
        if key.trim().is_empty() {
            return Err(Error::Config("MCP 环境变量/请求头名称不能为空".to_string()));
        }
    }
    Ok(())
}

impl Config {
    pub fn load(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let text = std::fs::read_to_string(path)?;
        let mut config: Config = serde_json::from_str(&text)?;
        config.normalize();
        Ok(config)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let text = serde_json::to_string_pretty(self)?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, text)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
        }
        if path.exists() {
            let _ = std::fs::remove_file(path);
        }
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn normalize(&mut self) {
        self.provider.base_url = self.provider.base_url.trim().trim_end_matches('/').to_string();
        if self.provider.base_url.is_empty() {
            self.provider.base_url = default_base_url();
        }
        self.provider.model = self.provider.model.trim().to_string();
        if self.provider.model.is_empty() {
            self.provider.model = default_model();
        }
        self.provider.temperature = self.provider.temperature.clamp(0.0, 2.0);
        self.provider.max_output_tokens = self.provider.max_output_tokens.clamp(256, 200_000);
        self.context.context_window = self.context.context_window.clamp(1024, 4_000_000);
        self.context.compression_threshold = self.context.compression_threshold.clamp(0.1, 0.95);
        self.context.keep_recent_messages = self.context.keep_recent_messages.clamp(2, 100);
        self.context.summary_max_tokens = self.context.summary_max_tokens.clamp(128, 8192);
        self.agent.max_iterations = self.agent.max_iterations.clamp(1, 100);
        self.agent.max_tool_output_chars = self.agent.max_tool_output_chars.clamp(1000, 500_000);
        self.agent.shell_timeout_secs = self.agent.shell_timeout_secs.clamp(1, 3600);
        self.agent.plugin_timeout_ms = self.agent.plugin_timeout_ms.clamp(1000, 600_000);
        self.web.normalize();
        if let Some(workspace) = &self.workspace {
            if workspace.trim().is_empty() {
                self.workspace = None;
            }
        }
    }

    pub fn api_key(&self) -> String {
        let key = self.provider.api_key.trim();
        if key.is_empty() {
            std::env::var("OPENAI_API_KEY").unwrap_or_default()
        } else {
            key.to_string()
        }
    }

    pub fn validate_web(&self) -> Result<()> {
        if self.web.enabled {
            self.web.validate()?;
        }
        Ok(())
    }

    pub fn validate_for_request(&self) -> Result<()> {
        if self.api_key().is_empty() {
            return Err(Error::Config("未配置 API Key，请在设置中填写".to_string()));
        }
        if !self.provider.base_url.starts_with("http://")
            && !self.provider.base_url.starts_with("https://")
        {
            return Err(Error::Config("Base URL 必须以 http:// 或 https:// 开头".to_string()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_config_without_web_defaults_to_disabled_bing() {
        let config: Config = serde_json::from_str("{}").unwrap();
        assert!(!config.web.enabled);
        assert_eq!(config.web.provider, WebSearchProvider::Bing);
        assert_eq!(config.web.max_results, 5);
    }

    #[test]
    fn validates_and_normalizes_web_config() {
        let mut config = Config::default();
        config.web.provider = WebSearchProvider::Searxng;
        config.web.searxng_url = " http://127.0.0.1:8888/ ".to_string();
        config.web.enabled = true;
        config.normalize();
        assert_eq!(config.web.searxng_url, "http://127.0.0.1:8888");
        assert!(config.validate_web().is_ok());

        config.web.searxng_url.clear();
        assert!(config.validate_web().is_err());
        config.web.enabled = false;
        assert!(config.validate_web().is_ok());
    }

    #[test]
    fn clamps_web_limits() {
        let mut config = Config::default();
        config.web.max_results = 99;
        config.web.timeout_secs = 1;
        config.web.fetch_max_chars = 1;
        config.normalize();
        assert_eq!(config.web.max_results, 10);
        assert_eq!(config.web.timeout_secs, 5);
        assert_eq!(config.web.fetch_max_chars, 1000);
    }
}
