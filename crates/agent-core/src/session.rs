use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::attachment::Attachment;
use crate::context::ContextStats;
use crate::error::{Error, Result};
use crate::model::{ModelSelection, ModelView};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    User,
    Assistant,
    Tool,
    System,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::User => "user",
            Role::Assistant => "assistant",
            Role::Tool => "tool",
            Role::System => "system",
        }
    }
}

/// 阅读器中当前打开的 PDF。打开时不立刻写入会话，而是在用户下一次
/// 发送消息时作为系统消息放在用户消息之前，告知模型当前打开的文档。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReaderDocument {
    pub name: String,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub pages: Option<u32>,
}

impl ReaderDocument {
    pub fn notice(&self) -> String {
        let name = self
            .name
            .replace(['\r', '\n'], " ")
            .trim()
            .chars()
            .take(200)
            .collect::<String>();
        let name = if name.is_empty() {
            "未命名 PDF".to_string()
        } else {
            name
        };
        let mut notice = format!("用户当前在阅读器中打开了 PDF《{name}》");
        if let Some(pages) = self.pages.filter(|pages| *pages > 0) {
            notice.push_str(&format!("，共 {pages} 页"));
        }
        let path = self
            .path
            .as_deref()
            .map(str::trim)
            .filter(|path| !path.is_empty());
        if let Some(path) = path {
            notice.push_str(&format!("，本机路径：{path}"));
            if std::path::Path::new(path).is_file() {
                notice.push_str(
                    "。需要查看或检索论文内容时，请直接使用 document_info / read_document / search_document 工具读取该文件。",
                );
            } else {
                notice.push_str("。该路径当前不可访问，无法直接读取文件内容。");
            }
        } else {
            notice.push_str("。当前没有可访问的本机文件路径，无法直接读取文件内容。");
        }
        notice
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
    /// 用户消息携带的附件，或 tool 消息读取到的图片（`read_image`）。
    /// 构建模型请求时，tool 消息里的图片会内联为紧随其后的一条合成 user 消息。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<Attachment>,
    #[serde(default)]
    pub is_error: bool,
    /// assistant 回复因流式传输中断而只写入了部分内容；重试时应在其后继续。
    #[serde(default, skip_serializing_if = "is_false")]
    pub interrupted: bool,
    /// 仅发给模型、不在聊天界面展示的合成消息（例如续写提示）。
    #[serde(default, skip_serializing_if = "is_false")]
    pub hidden: bool,
    pub created_at: DateTime<Utc>,
}

fn is_false(value: &bool) -> bool {
    !*value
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
            interrupted: false,
            hidden: false,
            created_at: Utc::now(),
        }
    }

    pub fn user(content: impl Into<String>) -> Self {
        Self::base(Role::User, content.into())
    }

    pub fn user_with_attachments(content: impl Into<String>, attachments: Vec<Attachment>) -> Self {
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

    pub fn hidden_user(content: impl Into<String>) -> Self {
        let mut message = Self::base(Role::User, content.into());
        message.hidden = true;
        message
    }

    pub fn system(content: impl Into<String>) -> Self {
        Self::base(Role::System, content.into())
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

/// Where `run_command` executes. Project files always remain in the host
/// workspace; this only selects the shell runtime.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SessionEnvironment {
    #[default]
    Native,
    Proot {
        /// Installed rootfs id managed by the Android PRoot runtime.
        id: String,
    },
}

impl SessionEnvironment {
    pub fn is_native(&self) -> bool {
        matches!(self, Self::Native)
    }

    pub fn proot_id(&self) -> Option<&str> {
        match self {
            Self::Native => None,
            Self::Proot { id } => Some(id),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Session {
    pub id: Uuid,
    pub title: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub workspace: String,
    #[serde(default)]
    pub environment: SessionEnvironment,
    /// Set once the model fields have been initialized. Old session files
    /// deserialize this as false so the one-time model migration can run.
    #[serde(default)]
    pub model_state_initialized: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_selection: Option<ModelSelection>,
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
    pub context: Option<ContextStats>,
    pub model: ModelView,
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
            environment: SessionEnvironment::Native,
            model_state_initialized: true,
            model_selection: None,
            messages: Vec::new(),
            summary: None,
            compactions: Vec::new(),
            stats: SessionStats::default(),
        }
    }

    pub fn with_environment(mut self, environment: SessionEnvironment) -> Self {
        self.environment = environment;
        self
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

    pub fn append_interrupted_assistant(
        &mut self,
        content: String,
        reasoning: Option<String>,
    ) -> Message {
        let mut message = Message::assistant(content, reasoning, Vec::new());
        message.interrupted = true;
        self.messages.push(message.clone());
        self.touch();
        message
    }

    pub fn append_hidden_user(&mut self, content: impl Into<String>) -> Message {
        let message = Message::hidden_user(content);
        self.messages.push(message.clone());
        self.touch();
        message
    }

    pub fn append_system(&mut self, content: impl Into<String>) -> Message {
        let message = Message::system(content);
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
        self.append_tool_with_attachments(tool_call_id, content, is_error, Vec::new())
    }

    pub fn append_tool_with_attachments(
        &mut self,
        tool_call_id: impl Into<String>,
        content: impl Into<String>,
        is_error: bool,
        attachments: Vec<Attachment>,
    ) -> Message {
        let mut message = Message::tool(tool_call_id, content, is_error);
        message.attachments = attachments;
        self.messages.push(message.clone());
        self.touch();
        message
    }

    /// 丢弃尾部没有完整 tool 结果的 tool_calls 组（例如进程在工具执行期间被杀），
    /// 避免把不完整的工具调用历史发给模型。
    pub fn drop_incomplete_tail(&mut self) {
        // 模型配置提示不能被当作普通尾部消息，否则会遮住未闭合的工具调用。
        let notices = self.pop_trailing_system_notices();
        loop {
            let Some(last) = self.messages.last() else {
                break;
            };
            let last_is_tool = last.role == Role::Tool;
            let last_is_tool_calls = last.role == Role::Assistant && !last.tool_calls.is_empty();
            if last_is_tool_calls {
                self.messages.pop();
                self.touch();
                continue;
            }
            if !last_is_tool {
                break;
            }
            let anchor = self.messages.iter().rposition(|message| {
                message.role == Role::Assistant && !message.tool_calls.is_empty()
            });
            let Some(anchor) = anchor else {
                while matches!(self.messages.last(), Some(message) if message.role == Role::Tool) {
                    self.messages.pop();
                }
                self.touch();
                continue;
            };
            let expected: Vec<&str> = self.messages[anchor]
                .tool_calls
                .iter()
                .map(|call| call.id.as_str())
                .collect();
            let tool_ids: Vec<&str> = self.messages[anchor + 1..]
                .iter()
                .filter(|message| message.role == Role::Tool)
                .filter_map(|message| message.tool_call_id.as_deref())
                .collect();
            if expected.iter().all(|id| tool_ids.contains(id)) {
                break;
            }
            self.messages.truncate(anchor);
            self.touch();
        }
        self.restore_system_notices(notices);
    }

    /// 重试前整理会话：保留已完成的 assistant / tool 结果，只丢弃尾部不完整的部分。
    /// 返回 `true` 表示尾部是被中断的 assistant 文本，调用方应追加续写提示后继续。
    pub fn retry_prepare(&mut self) -> Result<bool> {
        let notices = self.pop_trailing_system_notices();
        let result = (|| -> Result<bool> {
            self.drop_incomplete_tail();
            loop {
                let Some(last) = self.messages.last() else {
                    break;
                };
                if last.role != Role::Assistant {
                    break;
                }
                if last.tool_calls.is_empty() {
                    if last.interrupted {
                        if let Some(message) = self.messages.last_mut() {
                            message.interrupted = false;
                        }
                        self.touch();
                        return Ok(true);
                    }
                    self.messages.pop();
                    self.touch();
                } else {
                    // 没有紧跟 tool 结果的 assistant tool_calls 属于未完成的上一轮。
                    self.messages.pop();
                    self.touch();
                }
            }
            if !self
                .messages
                .iter()
                .any(|message| message.role == Role::User)
            {
                return Err(Error::Session("没有可重试的用户消息".to_string()));
            }
            self.touch();
            Ok(false)
        })();
        self.restore_system_notices(notices);
        result
    }

    fn pop_trailing_system_notices(&mut self) -> Vec<Message> {
        let mut notices = Vec::new();
        while matches!(
            self.messages.last(),
            Some(message) if message.role == Role::System
        ) {
            if let Some(message) = self.messages.pop() {
                notices.push(message);
            }
        }
        notices
    }

    fn restore_system_notices(&mut self, mut notices: Vec<Message>) {
        notices.reverse();
        self.messages.extend(notices);
    }

    pub fn last_user_message(&self) -> Option<&Message> {
        self.messages
            .iter()
            .rev()
            .find(|message| message.role == Role::User)
    }

    pub fn summary(&self) -> SessionSummary {
        SessionSummary {
            id: self.id,
            title: self.title.clone(),
            updated_at: self.updated_at,
            message_count: self
                .messages
                .iter()
                .filter(|message| !message.hidden)
                .count(),
        }
    }

    pub fn view(&self, context: Option<ContextStats>, model: ModelView) -> SessionView {
        SessionView {
            session: self.clone(),
            context,
            model,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool_call(id: &str) -> ToolCall {
        ToolCall {
            id: id.to_string(),
            name: "echo".to_string(),
            arguments: "{}".to_string(),
        }
    }

    #[test]
    fn retry_keeps_completed_tool_round() {
        let mut session = Session::new("/tmp");
        session.append_user("hi".to_string());
        session.append_assistant(String::new(), None, vec![tool_call("call_1")]);
        session.append_tool("call_1", "ok", false);
        assert!(!session.retry_prepare().unwrap());
        assert_eq!(session.messages.len(), 3);
    }

    #[test]
    fn retry_preserves_trailing_model_system_notices() {
        let mut session = Session::new("/tmp");
        session.append_user("hi".to_string());
        session.append_system("model changed");
        assert_eq!(
            session
                .messages
                .iter()
                .filter(|message| message.role == Role::System)
                .count(),
            1
        );
        assert!(!session.retry_prepare().unwrap());
        assert_eq!(session.messages.len(), 2);
        assert_eq!(session.messages[1].role, Role::System);
        assert!(!session.messages[1].hidden);
    }

    #[test]
    fn notice_does_not_hide_incomplete_tool_tail() {
        let mut session = Session::new("/tmp");
        session.append_user("hi".to_string());
        session.append_assistant(String::new(), None, vec![tool_call("call_1")]);
        session.append_tool("call_1", "ok", false);
        session.append_system("model changed");
        session.retry_prepare().unwrap();
        // Completed tool round remains, and the notice stays after it.
        assert_eq!(session.messages.len(), 4);
        assert_eq!(session.messages.last().unwrap().role, Role::System);

        let mut incomplete = Session::new("/tmp");
        incomplete.append_user("hi".to_string());
        incomplete.append_assistant(String::new(), None, vec![tool_call("call_1")]);
        incomplete.append_system("model changed");
        incomplete.drop_incomplete_tail();
        assert_eq!(incomplete.messages.len(), 2);
        assert_eq!(incomplete.messages[0].role, Role::User);
        assert_eq!(incomplete.messages[1].role, Role::System);
    }

    #[test]
    fn retry_drops_incomplete_tool_tail() {
        let mut session = Session::new("/tmp");
        session.append_user("hi".to_string());
        session.append_assistant(
            String::new(),
            None,
            vec![tool_call("call_1"), tool_call("call_2")],
        );
        session.append_tool("call_1", "ok", false);
        assert!(!session.retry_prepare().unwrap());
        assert_eq!(session.messages.len(), 1);
        assert_eq!(session.messages[0].role, Role::User);
    }

    #[test]
    fn retry_drops_trailing_unanswered_tool_calls() {
        let mut session = Session::new("/tmp");
        session.append_user("hi".to_string());
        session.append_assistant(String::new(), None, vec![tool_call("call_1")]);
        assert!(!session.retry_prepare().unwrap());
        assert_eq!(session.messages.len(), 1);
    }

    #[test]
    fn retry_marks_interrupted_assistant_for_continuation() {
        let mut session = Session::new("/tmp");
        session.append_user("hi".to_string());
        session.append_interrupted_assistant("partial".to_string(), None);
        assert!(session.retry_prepare().unwrap());
        assert_eq!(session.messages.len(), 2);
        assert!(!session.messages[1].interrupted);
    }

    #[test]
    fn retry_without_user_message_fails() {
        let mut session = Session::new("/tmp");
        session.append_assistant("hello".to_string(), None, Vec::new());
        assert!(session.retry_prepare().is_err());
    }

    #[test]
    fn environment_serialization_round_trips() {
        let environment = SessionEnvironment::Proot {
            id: "debian".to_string(),
        };
        let text = serde_json::to_string(&environment).unwrap();
        assert_eq!(text, r#"{"kind":"proot","id":"debian"}"#);
        let parsed: SessionEnvironment = serde_json::from_str(&text).unwrap();
        assert_eq!(parsed, environment);
        assert!(SessionEnvironment::default().is_native());
    }

    #[test]
    fn old_sessions_default_to_native_environment() {
        let session: Session = serde_json::from_value(serde_json::json!({
            "id": Uuid::new_v4(),
            "title": "旧会话",
            "created_at": Utc::now(),
            "updated_at": Utc::now(),
            "workspace": "/tmp"
        }))
        .unwrap();
        assert!(session.environment.is_native());
    }

    #[test]
    fn new_session_can_select_environment() {
        let session = Session::new("/tmp").with_environment(SessionEnvironment::Proot {
            id: "alpine".to_string(),
        });
        assert_eq!(session.environment.proot_id(), Some("alpine"));
    }

    #[test]
    fn reader_document_notice_mentions_name_pages_and_path() {
        let path = std::env::temp_dir().join(format!("minagent-reader-{}.pdf", Uuid::new_v4()));
        std::fs::write(&path, b"%PDF-1.4").unwrap();
        let document = ReaderDocument {
            name: "202408 DLCH.pdf".to_string(),
            path: Some(path.to_string_lossy().to_string()),
            pages: Some(16),
        };
        let notice = document.notice();
        assert!(notice.contains("202408 DLCH.pdf"));
        assert!(notice.contains("16"));
        assert!(notice.contains(&path.to_string_lossy().to_string()));
        assert!(notice.contains("document_info"));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn reader_document_notice_handles_missing_path() {
        let document = ReaderDocument {
            name: "scan.pdf".to_string(),
            path: None,
            pages: Some(3),
        };
        let notice = document.notice();
        assert!(notice.contains("scan.pdf"));
        assert!(notice.contains("无法直接读取"));
    }
}
