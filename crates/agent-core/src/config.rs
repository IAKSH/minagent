use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{Error, Result};
use crate::memory::MemoryConfig;

pub use crate::model::{
    default_base_url, default_context_window, default_max_output_tokens, default_model,
    default_temperature, ModelConfig, ModelRef, ModelSelection, ModelView, ProviderConfig,
    ReasoningEffort, ResolvedModel, DEFAULT_MODEL_ID, DEFAULT_PROVIDER_ID, LEGACY_MODEL_ID,
    LEGACY_PROVIDER_ID,
};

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

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
struct LegacyProviderConfig {
    base_url: String,
    api_key: String,
    model: String,
    temperature: f32,
    max_output_tokens: u32,
    reasoning_effort: Option<String>,
    extra_body: Option<Value>,
    include_usage: bool,
}

impl Default for LegacyProviderConfig {
    fn default() -> Self {
        Self {
            base_url: default_base_url(),
            api_key: String::new(),
            model: default_model(),
            temperature: default_temperature(),
            max_output_tokens: default_max_output_tokens(),
            reasoning_effort: None,
            extra_body: None,
            include_usage: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ContextConfig {
    /// Read from v1 files only; moved to each model by the migration.
    #[serde(rename = "context_window", skip_serializing)]
    legacy_context_window: u32,
    pub compression_threshold: f32,
    pub keep_recent_messages: usize,
    pub summary_max_tokens: u32,
}

impl Default for ContextConfig {
    fn default() -> Self {
        Self {
            legacy_context_window: 0,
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
    pub notify_model_changes: bool,
    /// Global override for the built-in system prompt. Empty means default.
    pub system_prompt: Option<String>,
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            max_iterations: default_max_iterations(),
            max_tool_output_chars: default_max_tool_output_chars(),
            shell_timeout_secs: default_shell_timeout_secs(),
            plugin_timeout_ms: default_plugin_timeout_ms(),
            notify_model_changes: false,
            system_prompt: None,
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
pub struct Config {
    #[serde(default)]
    pub version: u32,
    #[serde(rename = "provider", skip_serializing)]
    legacy_provider: Option<LegacyProviderConfig>,
    #[serde(default)]
    pub providers: Vec<ProviderConfig>,
    #[serde(default)]
    pub default_model: Option<ModelRef>,
    #[serde(default)]
    pub context: ContextConfig,
    #[serde(default)]
    pub agent: AgentConfig,
    #[serde(default)]
    pub ui: UiConfig,
    #[serde(default)]
    pub skills_disabled: Vec<String>,
    #[serde(default)]
    pub plugins_disabled: Vec<String>,
    #[serde(default)]
    pub mcp_servers: Vec<McpServerConfig>,
    #[serde(default)]
    pub web: WebConfig,
    #[serde(default)]
    pub memory: MemoryConfig,
    #[serde(default)]
    pub workspace: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: 2,
            legacy_provider: None,
            providers: vec![default_provider()],
            default_model: Some(ModelRef {
                provider_id: DEFAULT_PROVIDER_ID.to_string(),
                model_id: DEFAULT_MODEL_ID.to_string(),
            }),
            context: ContextConfig::default(),
            agent: AgentConfig::default(),
            ui: UiConfig::default(),
            skills_disabled: Vec::new(),
            plugins_disabled: Vec::new(),
            mcp_servers: Vec::new(),
            web: WebConfig::default(),
            memory: MemoryConfig::default(),
            workspace: None,
        }
    }
}

fn default_model_config(id: impl Into<String>) -> ModelConfig {
    ModelConfig {
        id: id.into(),
        ..ModelConfig::default()
    }
}

fn default_provider() -> ProviderConfig {
    ProviderConfig {
        id: DEFAULT_PROVIDER_ID.to_string(),
        name: "默认 Provider".to_string(),
        base_url: default_base_url(),
        api_key: String::new(),
        models: vec![default_model_config(DEFAULT_MODEL_ID)],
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

fn valid_id(value: &str) -> bool {
    let mut chars = value.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphanumeric())
        && value.len() <= 64
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn valid_base_url(value: &str) -> bool {
    (value.starts_with("http://") || value.starts_with("https://"))
        && reqwest::Url::parse(value)
            .map(|url| url.host_str().is_some())
            .unwrap_or(false)
}

impl Config {
    pub fn load(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let text = std::fs::read_to_string(path)?;
        let mut config: Config = serde_json::from_str(&text)?;
        config.normalize();
        if let Some(model) = &config.default_model {
            if config
                .find_provider_model(&model.provider_id, &model.model_id)
                .is_none()
            {
                config.default_model = None;
            }
        }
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

    fn migrate_v1(&mut self) {
        if self.version >= 2 {
            self.legacy_provider = None;
            return;
        }
        let legacy = self.legacy_provider.take();
        if self.providers.is_empty() {
            let (base_url, api_key, model, temperature, max_output_tokens, reasoning, extra, usage) =
                match legacy {
                    Some(legacy) => (
                        legacy.base_url,
                        legacy.api_key,
                        legacy.model,
                        legacy.temperature,
                        legacy.max_output_tokens,
                        legacy.reasoning_effort,
                        legacy.extra_body,
                        legacy.include_usage,
                    ),
                    None => {
                        let default = LegacyProviderConfig::default();
                        (
                            default.base_url,
                            default.api_key,
                            default.model,
                            default.temperature,
                            default.max_output_tokens,
                            default.reasoning_effort,
                            default.extra_body,
                            default.include_usage,
                        )
                    }
                };
            let context_window = if self.context.legacy_context_window == 0 {
                default_context_window()
            } else {
                self.context.legacy_context_window
            };
            let base_url = if base_url.trim().is_empty() {
                default_base_url()
            } else {
                base_url
            };
            let model = if model.trim().is_empty() {
                default_model()
            } else {
                model
            };
            self.providers.push(ProviderConfig {
                id: LEGACY_PROVIDER_ID.to_string(),
                name: "默认 Provider".to_string(),
                base_url,
                api_key,
                models: vec![ModelConfig {
                    id: LEGACY_MODEL_ID.to_string(),
                    model,
                    temperature,
                    max_output_tokens,
                    context_window,
                    supports_images: crate::model::default_supports_images(),
                    reasoning_effort: reasoning.as_deref().and_then(ReasoningEffort::parse),
                    extra_body: extra,
                    include_usage: usage,
                }],
            });
            if self.default_model.is_none() {
                self.default_model = Some(ModelRef {
                    provider_id: LEGACY_PROVIDER_ID.to_string(),
                    model_id: LEGACY_MODEL_ID.to_string(),
                });
            }
        }
        self.context.legacy_context_window = 0;
        self.version = 2;
    }

    pub fn normalize(&mut self) {
        self.migrate_v1();
        for provider in &mut self.providers {
            provider.id = provider.id.trim().to_string();
            provider.name = provider.name.trim().to_string();
            provider.base_url = provider
                .base_url
                .trim()
                .trim_end_matches('/')
                .to_string();
            provider.api_key = provider.api_key.trim().to_string();
            for model in &mut provider.models {
                model.id = model.id.trim().to_string();
                model.model = model.model.trim().to_string();
                model.temperature = model.temperature.clamp(0.0, 2.0);
                model.max_output_tokens = model.max_output_tokens.clamp(256, 200_000);
                model.context_window = model.context_window.clamp(1024, 4_000_000);
            }
        }
        self.context.compression_threshold = self.context.compression_threshold.clamp(0.1, 0.95);
        self.context.keep_recent_messages = self.context.keep_recent_messages.clamp(2, 100);
        self.context.summary_max_tokens = self.context.summary_max_tokens.clamp(128, 8192);
        self.agent.max_iterations = self.agent.max_iterations.clamp(1, 100);
        self.agent.max_tool_output_chars = self.agent.max_tool_output_chars.clamp(1000, 500_000);
        self.agent.shell_timeout_secs = self.agent.shell_timeout_secs.clamp(1, 3600);
        self.agent.plugin_timeout_ms = self.agent.plugin_timeout_ms.clamp(1000, 600_000);
        self.agent.system_prompt = self
            .agent
            .system_prompt
            .take()
            .and_then(|prompt| {
                let prompt = prompt.trim();
                (!prompt.is_empty()).then(|| prompt.to_string())
            });
        self.web.normalize();
        self.memory.normalize();
        if let Some(workspace) = &self.workspace {
            if workspace.trim().is_empty() {
                self.workspace = None;
            }
        }
    }

    pub fn validate_web(&self) -> Result<()> {
        if self.web.enabled {
            self.web.validate()?;
        }
        Ok(())
    }

    pub fn validate_memory(&self) -> Result<()> {
        self.memory.validate()
    }

    pub fn find_provider_model(
        &self,
        provider_id: &str,
        model_id: &str,
    ) -> Option<(&ProviderConfig, &ModelConfig)> {
        let provider = self.providers.iter().find(|item| item.id == provider_id)?;
        let model = provider.models.iter().find(|item| item.id == model_id)?;
        Some((provider, model))
    }

    pub fn resolve_model(&self, selection: &ModelSelection) -> Result<ResolvedModel> {
        let Some((provider, model)) =
            self.find_provider_model(&selection.provider_id, &selection.model_id)
        else {
            return Err(Error::Config(
                "所选模型已不存在，请在对话输入框重新选择模型".to_string(),
            ));
        };
        Ok(ResolvedModel {
            provider_id: provider.id.clone(),
            provider_name: provider.name.clone(),
            model_id: model.id.clone(),
            model: model.model.clone(),
            base_url: provider.base_url.clone(),
            api_key: provider.api_key(),
            temperature: model.temperature,
            max_output_tokens: model.max_output_tokens,
            context_window: model.context_window,
            supports_images: model.supports_images,
            reasoning_effort: selection.reasoning_effort,
            extra_body: model.extra_body.clone(),
            include_usage: model.include_usage,
        })
    }

    pub fn default_selection(&self) -> Option<ModelSelection> {
        let reference = self.default_model.as_ref()?;
        let (_, model) = self.find_provider_model(&reference.provider_id, &reference.model_id)?;
        Some(ModelSelection {
            provider_id: reference.provider_id.clone(),
            model_id: reference.model_id.clone(),
            reasoning_effort: model.reasoning_effort,
        })
    }

    pub fn model_view(&self, selection: Option<&ModelSelection>) -> ModelView {
        let Some(selection) = selection else {
            return ModelView::unavailable(None, "尚未选择模型");
        };
        match self.resolve_model(selection) {
            Ok(model) => ModelView::from_resolved(&model),
            Err(error) => ModelView::unavailable(Some(selection), error.to_string()),
        }
    }

    pub fn validate_for_request(&self, selection: &ModelSelection) -> Result<ResolvedModel> {
        let model = self.resolve_model(selection)?;
        if model.api_key.trim().is_empty() {
            return Err(Error::Config(format!(
                "Provider「{}」未配置 API Key，请在设置中填写",
                model.provider_name
            )));
        }
        if !valid_base_url(&model.base_url) {
            return Err(Error::Config(format!(
                "Provider「{}」的 Base URL 必须以 http:// 或 https:// 开头",
                model.provider_name
            )));
        }
        Ok(model)
    }

    pub fn validate(&self) -> Result<()> {
        let mut provider_ids = HashSet::new();
        let mut provider_names = HashSet::new();
        let mut model_ids = HashSet::new();
        for provider in &self.providers {
            if !valid_id(&provider.id) {
                return Err(Error::Config(
                    "Provider ID 必须为 1..=64 个 ASCII 字母、数字、- 或 _，且以字母或数字开头"
                        .to_string(),
                ));
            }
            if !provider_ids.insert(provider.id.as_str()) {
                return Err(Error::Config(format!("Provider ID 重复：{}", provider.id)));
            }
            if provider.name.is_empty() || provider.name.chars().count() > 80 {
                return Err(Error::Config(
                    "Provider 名称必须为 1..=80 字符".to_string(),
                ));
            }
            if !provider_names.insert(provider.name.as_str()) {
                return Err(Error::Config(format!(
                    "Provider 名称重复：{}",
                    provider.name
                )));
            }
            if !valid_base_url(&provider.base_url) {
                return Err(Error::Config(format!(
                    "Provider「{}」的 Base URL 必须是合法的 http(s) 地址",
                    provider.name
                )));
            }
            let mut names = HashSet::new();
            for model in &provider.models {
                if !valid_id(&model.id) {
                    return Err(Error::Config(
                        "模型 ID 必须为 1..=64 个 ASCII 字母、数字、- 或 _，且以字母或数字开头"
                            .to_string(),
                    ));
                }
                if !model_ids.insert(model.id.as_str()) {
                    return Err(Error::Config(format!("模型 ID 重复：{}", model.id)));
                }
                if model.model.is_empty() || model.model.chars().count() > 200 {
                    return Err(Error::Config(
                        "模型名称必须为 1..=200 字符".to_string(),
                    ));
                }
                if !names.insert(model.model.as_str()) {
                    return Err(Error::Config(format!(
                        "Provider「{}」中的模型名称重复：{}",
                        provider.name, model.model
                    )));
                }
                if let Some(extra) = &model.extra_body {
                    if !extra.is_object() && !extra.is_null() {
                        return Err(Error::Config(format!(
                            "模型「{}」的 extra_body 必须是 JSON 对象或 null",
                            model.model
                        )));
                    }
                }
            }
        }
        if let Some(reference) = &self.default_model {
            if self
                .find_provider_model(&reference.provider_id, &reference.model_id)
                .is_none()
            {
                return Err(Error::Config(
                    "默认模型已被删除，请先重新选择新会话默认模型".to_string(),
                ));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_image_input_defaults_to_enabled_and_roundtrips() {
        let mut config = Config::default();
        assert!(config.providers[0].models[0].supports_images);
        let mut legacy = serde_json::to_value(&config).unwrap();
        legacy["providers"][0]["models"][0]
            .as_object_mut()
            .unwrap()
            .remove("supports_images");
        let decoded: Config = serde_json::from_value(legacy).unwrap();
        assert!(decoded.providers[0].models[0].supports_images);

        config.providers[0].models[0].supports_images = false;
        let encoded = serde_json::to_string(&config).unwrap();
        let decoded: Config = serde_json::from_str(&encoded).unwrap();
        assert!(!decoded.providers[0].models[0].supports_images);
    }

    #[test]
    fn memory_config_is_optional_and_validated_when_enabled() {
        let mut config: Config = serde_json::from_str("{}").unwrap();
        assert!(!config.memory.enabled);
        config.memory.enabled = true;
        assert!(config.validate_memory().is_err());
        config.memory.embedding.api_key = "test-key".to_string();
        assert!(config.validate_memory().is_ok());
    }

    #[test]
    fn old_config_without_web_defaults_to_disabled_bing() {
        let config: Config = serde_json::from_str("{}").unwrap();
        assert!(!config.web.enabled);
        assert_eq!(config.web.provider, WebSearchProvider::Bing);
        assert_eq!(config.web.max_results, 5);
    }

    #[test]
    fn migrates_v1_provider_and_context_window() {
        let mut old = serde_json::json!({
            "version": 1,
            "provider": {
                "base_url": "http://localhost:8080/v1/",
                "api_key": "key",
                "model": "old-model",
                "temperature": 0.3,
                "max_output_tokens": 512,
                "reasoning_effort": "high",
                "extra_body": {"enable_thinking": true},
                "include_usage": false
            },
            "context": {"context_window": 32000, "compression_threshold": 0.5}
        });
        let mut config: Config = serde_json::from_value(old.take()).unwrap();
        config.normalize();
        assert_eq!(config.version, 2);
        assert_eq!(config.providers.len(), 1);
        let provider = &config.providers[0];
        assert_eq!(provider.id, LEGACY_PROVIDER_ID);
        assert_eq!(provider.base_url, "http://localhost:8080/v1");
        assert_eq!(provider.api_key, "key");
        let model = &provider.models[0];
        assert_eq!(model.model, "old-model");
        assert_eq!(model.context_window, 32_000);
        assert_eq!(model.reasoning_effort, Some(ReasoningEffort::High));
        assert_eq!(model.include_usage, false);
        assert!(config.validate().is_ok());

        let encoded = serde_json::to_value(&config).unwrap();
        assert!(encoded.get("provider").is_none());
        assert!(encoded["context"].get("context_window").is_none());
        let mut roundtrip: Config = serde_json::from_value(encoded).unwrap();
        roundtrip.normalize();
        assert_eq!(roundtrip.providers.len(), 1);
        assert_eq!(roundtrip.providers[0].models.len(), 1);
    }

    #[test]
    fn default_model_and_selection_include_reasoning() {
        let mut config = Config::default();
        assert!(config.validate().is_ok());
        config.providers[0].models[0].reasoning_effort = Some(ReasoningEffort::Low);
        let selection = config.default_selection().unwrap();
        assert_eq!(selection.reasoning_effort, Some(ReasoningEffort::Low));
        let model = config.resolve_model(&selection).unwrap();
        assert_eq!(model.model_id, DEFAULT_MODEL_ID);
        config.providers.clear();
        assert!(config.default_selection().is_none());
        assert!(config.resolve_model(&selection).is_err());
        assert!(!config.model_view(Some(&selection)).available);
    }

    #[test]
    fn validation_rejects_stale_default_and_duplicate_ids() {
        let mut config = Config::default();
        config.default_model = Some(ModelRef {
            provider_id: "missing".to_string(),
            model_id: "missing".to_string(),
        });
        assert!(config.validate().is_err());
        config.default_model = None;
        let duplicate = config.providers[0].models[0].clone();
        config.providers[0].models.push(duplicate);
        assert!(config.validate().is_err());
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
