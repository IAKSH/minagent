use crate::attachment::user_content_with_attachments;
use crate::llm::{ApiFunction, ApiMessage, ApiToolCall};
use crate::session::{Role, Session};

pub fn build_messages(session: &Session, system: &str) -> Vec<ApiMessage> {
    let mut messages = Vec::with_capacity(session.messages.len() + 1);
    let mut system_content = system.to_string();
    if let Some(summary) = &session.summary {
        if !summary.trim().is_empty() {
            system_content.push_str("\n\n## 更早对话的摘要（已自动压缩）\n");
            system_content.push_str(summary.trim());
        }
    }
    messages.push(ApiMessage::system(system_content));

    for message in &session.messages {
        match message.role {
            Role::User => messages.push(ApiMessage::user(user_content_with_attachments(
                &message.content,
                &message.attachments,
            ))),
            Role::Assistant => {
                let tool_calls = message
                    .tool_calls
                    .iter()
                    .map(|call| ApiToolCall {
                        id: call.id.clone(),
                        kind: "function".to_string(),
                        function: ApiFunction {
                            name: call.name.clone(),
                            arguments: call.arguments.clone(),
                        },
                    })
                    .collect();
                messages.push(ApiMessage::assistant(message.content.clone(), tool_calls));
            }
            Role::Tool => messages.push(ApiMessage::tool(
                message.tool_call_id.clone().unwrap_or_default(),
                message.content.clone(),
            )),
            Role::System => messages.push(ApiMessage::system(message.content.clone())),
        }
    }
    messages
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::attachment::Attachment;
    use crate::session::Session;
    use uuid::Uuid;

    fn sample_attachment() -> Attachment {
        Attachment {
            id: Uuid::new_v4().to_string(),
            name: "notes.md".to_string(),
            path: "/tmp/ws/.minagent/uploads/session/abc-notes.md".to_string(),
            mime: "text/markdown".to_string(),
            size: 128,
            kind: "file".to_string(),
        }
    }

    #[test]
    fn user_message_includes_attachment_path() {
        let mut session = Session::new("/tmp/ws");
        session.append_user_with_attachments("请看看这个".to_string(), vec![sample_attachment()]);
        let messages = build_messages(&session, "system");
        assert_eq!(messages.len(), 2);
        assert!(messages[1].content.starts_with("请看看这个"));
        assert!(messages[1].content.contains("notes.md"));
        assert!(messages[1]
            .content
            .contains("/tmp/ws/.minagent/uploads/session/abc-notes.md"));
    }

    #[test]
    fn attachment_only_message_has_prompt_content() {
        let mut session = Session::new("/tmp/ws");
        session.append_user_with_attachments(String::new(), vec![sample_attachment()]);
        let messages = build_messages(&session, "system");
        assert!(messages[1].content.starts_with("[用户上传的附件"));
        assert!(messages[1].content.contains("notes.md"));
    }

    #[test]
    fn hidden_model_notice_keeps_system_role_and_position() {
        let mut session = Session::new("/tmp/ws");
        session.append_user("hi".to_string());
        session.append_hidden_system("switch notice");
        session.append_user("next".to_string());
        let messages = build_messages(&session, "system");
        assert_eq!(messages[1].role, "user");
        assert_eq!(messages[2].role, "system");
        assert_eq!(messages[2].content, "switch notice");
        assert_eq!(messages[3].role, "user");
    }
}
