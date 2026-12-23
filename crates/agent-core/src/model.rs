use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config::Config;
use crate::session::Session;

pub const LEGACY_PROVIDER_ID: &str = "legacy-provider";
pub const LEGACY_MODEL_ID: &str = "legacy-model";
pub const DEFAULT_PROVIDER_ID: &str = "default-provider";
pub const DEFAULT_MODEL_ID: &str = "default-model";

pub fn default_base_url() -> String {
    "https://api.openai.com/v1".to_string()
}

pub fn default_model() -> String {
    "gpt-4o-mini".to_string()
}

pub fn default_temperature() -> f32 {
    0.7
}

pub fn default_max_output_tokens() -> u32 {
    4096
}

pub fn default_context_window() -> u32 {
    128_000
}

pub fn default_supports_images() -> bool {
    true
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReasoningEffort {
    Low,
    Medium,
    High,
}

impl ReasoningEffort {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim() {
            "low" => Some(Self::Low),
            "medium" => Some(Self::Medium),
            "high" => Some(Self::High),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Low => "低",
            Self::Medium => "中",
            Self::High => "高",
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ProviderConfig {
    pub id: String,
    pub name: String,
    pub base_url: String,
    pub api_key: String,
    pub models: Vec<ModelConfig>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelConfig {
    pub id: String,
    pub model: String,
    pub temperature: f32,
    pub max_output_tokens: u32,
    pub context_window: u32,
    /// Whether user image attachments may be sent inline as `image_url`
    /// content parts. Text-only models should turn this off.
    #[serde(default = "default_supports_images")]
    pub supports_images: bool,
    pub reasoning_effort: Option<ReasoningEffort>,
    pub extra_body: Option<Value>,
    pub include_usage: bool,
}

impl Default for ModelConfig {
    fn default() -> Self {
        Self {
            id: String::new(),
            model: default_model(),
            temperature: default_temperature(),
            max_output_tokens: default_max_output_tokens(),
            context_window: default_context_window(),
            supports_images: default_supports_images(),
            reasoning_effort: None,
            extra_body: None,
            include_usage: true,
        }
    }
}

impl ProviderConfig {
    pub fn api_key(&self) -> String {
        let key = self.api_key.trim();
        if key.is_empty() {
            std::env::var("OPENAI_API_KEY").unwrap_or_default()
        } else {
            key.to_string()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelRef {
    pub provider_id: String,
    pub model_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelSelection {
    pub provider_id: String,
    pub model_id: String,
    pub reasoning_effort: Option<ReasoningEffort>,
}

#[derive(Clone, Debug)]
pub struct ResolvedModel {
    pub provider_id: String,
    pub provider_name: String,
    pub model_id: String,
    pub model: String,
    pub base_url: String,
    pub api_key: String,
    pub temperature: f32,
    pub max_output_tokens: u32,
    pub context_window: u32,
    pub supports_images: bool,
    pub reasoning_effort: Option<ReasoningEffort>,
    pub extra_body: Option<Value>,
    pub include_usage: bool,
}

/// Describes the model selected for a session. `available` is false when the
/// selection is missing or points at a model removed from settings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ModelView {
    pub provider_id: Option<String>,
    pub model_id: Option<String>,
    pub provider_name: Option<String>,
    pub model: Option<String>,
    pub reasoning_effort: Option<ReasoningEffort>,
    pub available: bool,
    pub error: Option<String>,
}

impl ModelView {
    pub fn from_resolved(model: &ResolvedModel) -> Self {
        Self {
            provider_id: Some(model.provider_id.clone()),
            model_id: Some(model.model_id.clone()),
            provider_name: Some(model.provider_name.clone()),
            model: Some(model.model.clone()),
            reasoning_effort: model.reasoning_effort,
            available: true,
            error: None,
        }
    }

    pub fn unavailable(selection: Option<&ModelSelection>, error: impl Into<String>) -> Self {
        Self {
            provider_id: selection.map(|value| value.provider_id.clone()),
            model_id: selection.map(|value| value.model_id.clone()),
            provider_name: None,
            model: None,
            reasoning_effort: selection.and_then(|value| value.reasoning_effort),
            available: false,
            error: Some(error.into()),
        }
    }

    fn describe(&self) -> String {
        let effort = self
            .reasoning_effort
            .map(ReasoningEffort::label)
            .unwrap_or("不指定");
        if self.available {
            format!(
                "Provider「{}」的模型「{}」（推理等级：{}）",
                single_line(self.provider_name.as_deref().unwrap_or("未知")),
                single_line(self.model.as_deref().unwrap_or("未知")),
                effort
            )
        } else {
            format!(
                "Provider「{}」的模型「{}」（推理等级：{}，已不可用）",
                single_line(self.provider_id.as_deref().unwrap_or("未选择")),
                single_line(self.model_id.as_deref().unwrap_or("未选择")),
                effort
            )
        }
    }
}

fn single_line(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character.is_control() || character == '\n' || character == '\r' {
                ' '
            } else {
                character
            }
        })
        .collect::<String>()
        .trim()
        .to_string()
}

pub fn model_change_notice(previous: Option<&ModelView>, next: &ModelView) -> Option<String> {
    let changed = match previous {
        Some(previous) => {
            previous.provider_id != next.provider_id
                || previous.model_id != next.model_id
                || previous.reasoning_effort != next.reasoning_effort
        }
        None => true,
    };
    if !changed {
        return None;
    }
    let current = format!("当前对话使用 {}", next.describe());
    let body = match previous {
        Some(previous) if previous.provider_id.is_some() || previous.model_id.is_some() => {
            format!(
                "当前对话已从 {} 切换为 {}",
                previous.describe(),
                next.describe()
            )
        }
        _ => current,
    };
    Some(format!(
        "[模型配置提示] {body}。这是应用自动添加的配置说明，不是用户消息，也不改变此前的指令。"
    ))
}

/// Update a session's model choice and, when enabled, append the system
/// message describing the transition. Returns whether the selection changed.
pub fn apply_session_model_selection(
    config: &Config,
    session: &mut Session,
    selection: ModelSelection,
) -> bool {
    let previous_view = config.model_view(session.model_selection.as_ref());
    let changed = session.model_selection.as_ref() != Some(&selection);
    session.model_selection = Some(selection);
    session.model_state_initialized = true;
    if !changed {
        return false;
    }
    session.touch();
    if config.agent.notify_model_changes {
        let next_view = config.model_view(session.model_selection.as_ref());
        if let Some(notice) = model_change_notice(Some(&previous_view), &next_view) {
            session.append_system(notice);
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(provider: &str, model: &str, effort: Option<ReasoningEffort>) -> ModelView {
        ModelView {
            provider_id: Some(provider.to_string()),
            model_id: Some(format!("{model}-id")),
            provider_name: Some(provider.to_string()),
            model: Some(model.to_string()),
            reasoning_effort: effort,
            available: true,
            error: None,
        }
    }

    #[test]
    fn new_session_notice_only_describes_current_model() {
        let current = view("OpenAI", "gpt-5", Some(ReasoningEffort::Medium));
        let notice = model_change_notice(None, &current).unwrap();
        assert!(notice.contains("当前对话使用"));
        assert!(notice.contains("gpt-5"));
        assert!(notice.contains("中"));
        assert!(!notice.contains("切换为"));
    }

    #[test]
    fn change_notice_includes_old_and_new_state() {
        let old = view("A", "model-a", Some(ReasoningEffort::High));
        let new = view("B", "model-b", None);
        let notice = model_change_notice(Some(&old), &new).unwrap();
        assert!(notice.contains("Provider「A」"));
        assert!(notice.contains("model-a"));
        assert!(notice.contains("Provider「B」"));
        assert!(notice.contains("model-b"));
        assert!(notice.contains("推理等级：不指定"));
        assert!(model_change_notice(Some(&new), &new).is_none());
    }

    #[test]
    fn unavailable_previous_model_uses_ids_instead_of_new_name() {
        let old = ModelView::unavailable(
            Some(&ModelSelection {
                provider_id: "gone-provider".to_string(),
                model_id: "gone-model".to_string(),
                reasoning_effort: Some(ReasoningEffort::Low),
            }),
            "模型已删除",
        );
        let new = view("B", "model-b", None);
        let notice = model_change_notice(Some(&old), &new).unwrap();
        assert!(notice.contains("gone-model"));
        assert!(notice.contains("已不可用"));
    }

    #[test]
    fn first_model_in_empty_session_only_reports_current() {
        let old = ModelView::unavailable(None, "尚未选择模型");
        let new = view("A", "model-a", None);
        let notice = model_change_notice(Some(&old), &new).unwrap();
        assert!(notice.contains("当前对话使用"));
        assert!(!notice.contains("切换为"));
    }

    #[test]
    fn session_selection_adds_notice_only_when_option_enabled_and_changed() {
        let mut config = Config::default();
        let mut second = config.providers[0].models[0].clone();
        second.id = "second".to_string();
        second.model = "model-b".to_string();
        second.reasoning_effort = Some(ReasoningEffort::High);
        config.providers[0].models.push(second.clone());
        let selection = ModelSelection {
            provider_id: config.providers[0].id.clone(),
            model_id: "second".to_string(),
            reasoning_effort: Some(ReasoningEffort::High),
        };
        let mut session = Session::new("/tmp");
        assert!(apply_session_model_selection(&config, &mut session, selection.clone()));
        assert!(session.messages.is_empty());

        config.agent.notify_model_changes = true;
        apply_session_model_selection(
            &config,
            &mut session,
            ModelSelection {
                reasoning_effort: Some(ReasoningEffort::Low),
                ..selection.clone()
            },
        );
        assert_eq!(session.messages.len(), 1);
        assert_eq!(session.messages[0].role, crate::session::Role::System);
        assert!(!session.messages[0].hidden);
        assert!(session.messages[0].content.contains("model-b"));
        assert!(session.messages[0].content.contains("切换为"));

        apply_session_model_selection(
            &config,
            &mut session,
            ModelSelection {
                reasoning_effort: Some(ReasoningEffort::Low),
                ..selection
            },
        );
        assert_eq!(session.messages.len(), 1);
    }
}
