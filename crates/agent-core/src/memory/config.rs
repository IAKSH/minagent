use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::model::default_base_url;

fn default_auto_recall() -> bool {
    true
}

fn default_model() -> String {
    "text-embedding-3-small".to_string()
}

fn default_batch_size() -> usize {
    32
}

fn default_timeout_secs() -> u64 {
    60
}

fn default_chat_top_k() -> usize {
    5
}

fn default_workspace_top_k() -> usize {
    5
}

fn default_min_similarity() -> f32 {
    0.25
}

fn default_max_context_tokens() -> usize {
    1500
}

fn default_recent_messages() -> usize {
    4
}

fn default_max_query_chars() -> usize {
    2000
}

fn default_true() -> bool {
    true
}

/// Per-profile embedding endpoint configuration for memory and retrieval.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct MemoryEmbeddingConfig {
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    /// Optional dimension request (e.g. OpenAI `dimensions`). Indexes record
    /// the actual dimension returned by the provider.
    pub dimensions: Option<usize>,
    pub batch_size: usize,
    pub timeout_secs: u64,
}

impl Default for MemoryEmbeddingConfig {
    fn default() -> Self {
        Self {
            base_url: default_base_url(),
            api_key: String::new(),
            model: default_model(),
            dimensions: None,
            batch_size: default_batch_size(),
            timeout_secs: default_timeout_secs(),
        }
    }
}

impl MemoryEmbeddingConfig {
    pub fn effective_api_key(&self) -> String {
        let key = self.api_key.trim();
        if key.is_empty() {
            std::env::var("OPENAI_API_KEY").unwrap_or_default()
        } else {
            key.to_string()
        }
    }

    pub fn normalized_base_url(&self) -> String {
        self.base_url.trim().trim_end_matches('/').to_string()
    }

    pub fn normalize(&mut self) {
        self.base_url = self.normalized_base_url();
        self.api_key = self.api_key.trim().to_string();
        self.model = self.model.trim().to_string();
        self.batch_size = self.batch_size.clamp(1, 128);
        self.timeout_secs = self.timeout_secs.clamp(5, 300);
    }

    pub fn validate(&self) -> Result<()> {
        let base_url = self.normalized_base_url();
        let parsed = reqwest::Url::parse(&base_url)
            .map_err(|_| Error::Config("Embedding Base URL 不是合法 URL".to_string()))?;
        if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
            return Err(Error::Config(
                "Embedding Base URL 必须以 http:// 或 https:// 开头".to_string(),
            ));
        }
        if self.model.trim().is_empty() || self.model.chars().count() > 200 {
            return Err(Error::Config(
                "Embedding 模型名称必须为 1..=200 字符".to_string(),
            ));
        }
        if self.effective_api_key().trim().is_empty() {
            return Err(Error::Config(
                "未配置 Embedding API Key（可填写此处或设置 OPENAI_API_KEY）".to_string(),
            ));
        }
        if let Some(dimensions) = self.dimensions {
            if !(1..=8192).contains(&dimensions) {
                return Err(Error::Config(
                    "Embedding 维度必须在 1..=8192 之间".to_string(),
                ));
            }
        }
        if !(1..=128).contains(&self.batch_size) {
            return Err(Error::Config(
                "Embedding 批量大小必须在 1..=128 之间".to_string(),
            ));
        }
        if !(5..=300).contains(&self.timeout_secs) {
            return Err(Error::Config(
                "Embedding 超时必须在 5..=300 秒之间".to_string(),
            ));
        }
        Ok(())
    }

    /// Whether an index built with `spec` can be queried with this config.
    pub fn matches_spec(&self, spec: &EmbeddingSpec) -> bool {
        self.normalized_base_url() == spec.base_url
            && self.model.trim() == spec.model
            && self
                .dimensions
                .map(|dimensions| dimensions == spec.dimensions)
                .unwrap_or(true)
    }
}

/// Runtime retrieval tuning.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct MemoryRecallConfig {
    pub chat_top_k: usize,
    pub workspace_top_k: usize,
    pub min_similarity: f32,
    pub max_context_tokens: usize,
    pub recent_messages: usize,
    pub max_query_chars: usize,
}

impl Default for MemoryRecallConfig {
    fn default() -> Self {
        Self {
            chat_top_k: default_chat_top_k(),
            workspace_top_k: default_workspace_top_k(),
            min_similarity: default_min_similarity(),
            max_context_tokens: default_max_context_tokens(),
            recent_messages: default_recent_messages(),
            max_query_chars: default_max_query_chars(),
        }
    }
}

impl MemoryRecallConfig {
    pub fn normalize(&mut self) {
        self.chat_top_k = self.chat_top_k.clamp(1, 20);
        self.workspace_top_k = self.workspace_top_k.clamp(1, 20);
        self.min_similarity = self.min_similarity.clamp(0.0, 1.0);
        self.max_context_tokens = self.max_context_tokens.clamp(128, 8192);
        self.recent_messages = self.recent_messages.clamp(0, 20);
        self.max_query_chars = self.max_query_chars.clamp(256, 16_000);
    }

    pub fn validate(&self) -> Result<()> {
        if !(1..=20).contains(&self.chat_top_k)
            || !(1..=20).contains(&self.workspace_top_k)
            || !(0.0..=1.0).contains(&self.min_similarity)
            || !(128..=8192).contains(&self.max_context_tokens)
            || self.recent_messages > 20
            || !(256..=16_000).contains(&self.max_query_chars)
        {
            return Err(Error::Config("记忆检索参数超出允许范围".to_string()));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct MemoryWorkspaceConfig {
    pub enabled: bool,
    pub auto_index: bool,
}

impl Default for MemoryWorkspaceConfig {
    fn default() -> Self {
        Self {
            enabled: default_true(),
            auto_index: default_true(),
        }
    }
}

/// Top-level memory/RAG switch and configuration.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct MemoryConfig {
    pub enabled: bool,
    pub auto_recall: bool,
    pub embedding: MemoryEmbeddingConfig,
    pub recall: MemoryRecallConfig,
    pub workspace: MemoryWorkspaceConfig,
}

impl Default for MemoryConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            auto_recall: default_auto_recall(),
            embedding: MemoryEmbeddingConfig::default(),
            recall: MemoryRecallConfig::default(),
            workspace: MemoryWorkspaceConfig::default(),
        }
    }
}

impl MemoryConfig {
    pub fn normalize(&mut self) {
        self.embedding.normalize();
        self.recall.normalize();
    }

    pub fn validate(&self) -> Result<()> {
        if !self.enabled {
            return Ok(());
        }
        self.embedding.validate()?;
        self.recall.validate()?;
        Ok(())
    }

    /// Whether two configurations point at the same embedding endpoint/model.
    /// Dimensions are checked separately against the stored index identity.
    pub fn same_embedding_endpoint(&self, other: &Self) -> bool {
        self.embedding.normalized_base_url() == other.embedding.normalized_base_url()
            && self.embedding.model.trim() == other.embedding.model.trim()
    }
}

/// Identity stored with each index so incompatible embeddings are never mixed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmbeddingSpec {
    pub base_url: String,
    pub model: String,
    pub dimensions: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_disabled_and_backwards_compatible() {
        let config: MemoryConfig = serde_json::from_str("{}").unwrap();
        assert!(!config.enabled);
        assert!(config.auto_recall);
        assert!(config.workspace.enabled);
        assert!(config.workspace.auto_index);
        assert_eq!(config.embedding.model, "text-embedding-3-small");
        assert_eq!(config.recall.chat_top_k, 5);
    }

    #[test]
    fn enabled_config_requires_key_and_valid_url() {
        let mut config = MemoryConfig::default();
        config.enabled = true;
        config.embedding.api_key = "test-key".to_string();
        config.validate().unwrap();

        config.embedding.base_url = "ftp://example.com".to_string();
        assert!(config.validate().is_err());

        config.embedding.base_url = "https://api.example.com/v1".to_string();
        config.embedding.model = " ".to_string();
        assert!(config.validate().is_err());
    }

    #[test]
    fn normalize_clamps_recall_settings() {
        let mut config = MemoryConfig::default();
        config.recall.chat_top_k = 0;
        config.recall.min_similarity = 4.0;
        config.recall.max_context_tokens = 10;
        config.normalize();
        assert_eq!(config.recall.chat_top_k, 1);
        assert_eq!(config.recall.min_similarity, 1.0);
        assert_eq!(config.recall.max_context_tokens, 128);
    }

    #[test]
    fn spec_matching_checks_model_base_and_requested_dimension() {
        let spec = EmbeddingSpec {
            base_url: "https://api.example.com/v1".to_string(),
            model: "embed".to_string(),
            dimensions: 1024,
        };
        let mut config = MemoryEmbeddingConfig {
            base_url: "https://api.example.com/v1/".to_string(),
            model: "embed".to_string(),
            ..MemoryEmbeddingConfig::default()
        };
        assert!(config.matches_spec(&spec));
        config.dimensions = Some(1024);
        assert!(config.matches_spec(&spec));
        config.dimensions = Some(768);
        assert!(!config.matches_spec(&spec));
        config.dimensions = None;
        config.model = "other".to_string();
        assert!(!config.matches_spec(&spec));
    }
}
