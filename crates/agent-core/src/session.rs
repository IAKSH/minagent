use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::attachment::Attachment;
use crate::context::ContextStats;
use crate::error::{Error, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    User,
    Assistant,
    Tool,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::User => "user",
            Role::Assistant => "assistant",
            Role::Tool => "tool",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Message {
    pub id: Uuid,
    pub role: Role,
    pub content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_calls: Vec<ToolCall>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// 用户消息携带的附件（assistant / tool 消息为空）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<Attachment>,
    #[serde(default)]
    pub is_error: bool,
    pub created_at: DateTime<Utc>,
}

impl Message {
    fn base(role: Role, content: String) -> Self {
        Self {
            id: Uuid::new_v4(),
            role,
            content,
            reasoning: None,
            tool_calls: Vec::new(),
            tool_call_id: None,
            attachments: Vec::new(),
            is_error: false,
            created_at: Utc::now(),
        }
    }

    pub fn user(content: impl Into<String>) -> Self {
        Self::base(Role::User, content.into())
    }

    pub fn user_with_attachments(
        content: impl Into<String>,
        attachments: Vec<Attachment>,
    ) -> Self {
        let mut message = Self::base(Role::User, content.into());
        message.attachments = attachments;
        message
    }

    pub fn assistant(
        content: impl Into<String>,
        reasoning: Option<String>,
        tool_calls: Vec<ToolCall>,
    ) -> Self {
        let mut message = Self::base(Role::Assistant, content.into());
        message.reasoning = reasoning.filter(|value| !value.trim().is_empty());
        message.tool_calls = tool_calls;
        message
    }

    pub fn tool(
        tool_call_id: impl Into<String>,
        content: impl Into<String>,
        is_error: bool,
    ) -> Self {
        let mut message = Self::base(Role::Tool, content.into());
        message.tool_call_id = Some(tool_call_id.into());
        message.is_error = is_error;
        message
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionStats {
    pub llm_calls: u64,
    pub tool_calls: u64,
    pub compactions: u64,
    pub prompt_tokens_total: u64,
    pub completion_tokens_total: u64,
    pub last_prompt_tokens: Option<u32>,
    pub last_completion_tokens: Option<u32>,
    pub compaction_tokens: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CompactionRecord {
    pub at: DateTime<Utc>,
    pub removed_messages: usize,
    pub summary_chars: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Session {
    pub id: Uuid,
    pub title: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub workspace: String,
    #[serde(default)]
    pub messages: Vec<Message>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(default)]
    pub compactions: Vec<CompactionRecord>,
    #[serde(default)]
    pub stats: SessionStats,
}

#[derive(Clone, Debug, Serialize)]
pub struct SessionSummary {
    pub id: Uuid,
    pub title: String,
    pub updated_at: DateTime<Utc>,
    pub message_count: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct SessionView {
    #[serde(flatten)]
    pub session: Session,
    pub context: ContextStats,
}

impl Session {
    pub fn new(workspace: impl Into<String>) -> Self {
        let now = Utc::now();
        Self {
            id: Uuid::new_v4(),
            title: "新会话".to_string(),
            created_at: now,
            updated_at: now,
            workspace: workspace.into(),
            messages: Vec::new(),
            summary: None,
            compactions: Vec::new(),
            stats: SessionStats::default(),
        }
    }

    pub fn touch(&mut self) {
        self.updated_at = Utc::now();
    }

    pub fn ensure_title_from(&mut self, text: &str) {
        if self.title != "新会话" {
            return;
        }
        let compact: String = text
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .unwrap_or("新会话")
            .chars()
            .take(40)
            .collect();
        if !compact.is_empty() {
            self.title = compact;
        }
    }

    pub fn append_user(&mut self, text: String) -> Message {
        self.append_user_with_attachments(text, Vec::new())
    }

    pub fn append_user_with_attachments(
        &mut self,
        text: String,
        attachments: Vec<Attachment>,
    ) -> Message {
        if text.trim().is_empty() {
            if let Some(first) = attachments.first() {
                self.ensure_title_from(&first.name);
            }
        } else {
            self.ensure_title_from(&text);
        }
        let message = Message::user_with_attachments(text, attachments);
        self.messages.push(message.clone());
        self.touch();
        message
    }

    pub fn append_assistant(
        &mut self,
        content: String,
        reasoning: Option<String>,
        tool_calls: Vec<ToolCall>,
    ) -> Message {
        let message = Message::assistant(content, reasoning, tool_calls);
        self.messages.push(message.clone());
        self.touch();
        message
    }

    pub fn append_tool(
        &mut self,
        tool_call_id: impl Into<String>,
        content: impl Into<String>,
        is_error: bool,
    ) -> Message {
        let message = Message::tool(tool_call_id, content, is_error);
        self.messages.push(message.clone());
        self.touch();
        message
    }

    pub fn retry_prepare(&mut self) -> Result<()> {
        let Some(index) = self.messages.iter().rposition(|message| message.role == Role::User) else {
            return Err(Error::Session("没有可重试的用户消息".to_string()));
        };
        self.messages.truncate(index + 1);
        self.touch();
        Ok(())
    }

    pub fn last_user_message(&self) -> Option<&Message> {
        self.messages.iter().rev().find(|message| message.role == Role::User)
    }

    pub fn summary(&self) -> SessionSummary {
        SessionSummary {
            id: self.id,
            title: self.title.clone(),
            updated_at: self.updated_at,
            message_count: self.messages.len(),
        }
    }

    pub fn view(&self, context: ContextStats) -> SessionView {
        SessionView {
            session: self.clone(),
            context,
        }
    }
}

