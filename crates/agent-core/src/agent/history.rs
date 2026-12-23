use crate::attachment::{
    can_inline_image, inline_image_data_url, user_content_with_attachments,
    user_content_with_inlined_images, MAX_INLINE_IMAGE_TOTAL_BYTES,
};
use crate::llm::{ApiContentPart, ApiFunction, ApiMessage, ApiToolCall};
use crate::session::{Message, Role, Session};

pub fn build_messages(
    session: &Session,
    system: &str,
    supports_images: bool,
) -> Vec<ApiMessage> {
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
            Role::User => messages.push(user_message(message, supports_images)),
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

fn user_message(message: &Message, supports_images: bool) -> ApiMessage {
    if !supports_images || message.attachments.is_empty() {
        return ApiMessage::user(user_content_with_attachments(
            &message.content,
            &message.attachments,
        ));
    }
    let mut inlined = Vec::new();
    let mut images = Vec::new();
    let mut inline_bytes = 0u64;
    for (index, attachment) in message.attachments.iter().enumerate() {
        if !can_inline_image(attachment) {
            continue;
        }
        let size = std::fs::metadata(&attachment.path)
            .map(|metadata| metadata.len())
            .unwrap_or(u64::MAX);
        if inline_bytes.saturating_add(size) > MAX_INLINE_IMAGE_TOTAL_BYTES {
            continue;
        }
        let Some(url) = inline_image_data_url(attachment) else {
            continue;
        };
        inline_bytes = inline_bytes.saturating_add(size);
        inlined.push(index);
        images.push(url);
    }
    let text = user_content_with_inlined_images(&message.content, &message.attachments, &inlined);
    if images.is_empty() {
        return ApiMessage::user(text);
    }
    let mut parts = Vec::with_capacity(images.len() + 1);
    if !text.trim().is_empty() {
        parts.push(ApiContentPart::text(text));
    }
    for url in images {
        parts.push(ApiContentPart::image_url(url));
    }
    ApiMessage::user(parts)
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
        let messages = build_messages(&session, "system", true);
        assert_eq!(messages.len(), 2);
        let text = messages[1].content.as_text().unwrap();
        assert!(text.starts_with("请看看这个"));
        assert!(text.contains("notes.md"));
        assert!(messages[1]
            .content
            .as_text()
            .unwrap()
            .contains("/tmp/ws/.minagent/uploads/session/abc-notes.md"));
    }

    #[test]
    fn attachment_only_message_has_prompt_content() {
        let mut session = Session::new("/tmp/ws");
        session.append_user_with_attachments(String::new(), vec![sample_attachment()]);
        let messages = build_messages(&session, "system", true);
        let text = messages[1].content.as_text().unwrap();
        assert!(text.starts_with("[用户上传的附件"));
        assert!(text.contains("notes.md"));
    }

    #[test]
    fn model_notice_keeps_system_role_and_position() {
        let mut session = Session::new("/tmp/ws");
        session.append_user("hi".to_string());
        session.append_system("switch notice");
        session.append_user("next".to_string());
        let messages = build_messages(&session, "system", true);
        assert_eq!(messages[1].role, "user");
        assert_eq!(messages[2].role, "system");
        assert_eq!(messages[2].content.as_text(), Some("switch notice"));
        assert_eq!(messages[3].role, "user");
    }

    #[test]
    fn inlines_images_when_model_supports_image_input() {
        let dir = std::env::temp_dir().join(format!("minagent-history-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("shot.png");
        std::fs::write(&path, b"fake-png").unwrap();
        let attachment = Attachment {
            id: "image-1".to_string(),
            name: "shot.png".to_string(),
            path: path.to_string_lossy().to_string(),
            mime: "image/png".to_string(),
            size: 8,
            kind: "image".to_string(),
        };
        let mut session = Session::new("/tmp/ws");
        session.append_user_with_attachments("描述截图".to_string(), vec![attachment]);

        let messages = build_messages(&session, "system", true);
        let parts = match &messages[1].content {
            crate::llm::ApiContent::Parts(parts) => parts,
            other => panic!("expected content parts, got {other:?}"),
        };
        assert_eq!(parts.len(), 2);
        let text = match &parts[0] {
            ApiContentPart::Text { text } => text,
            other => panic!("expected text part, got {other:?}"),
        };
        assert!(text.contains("已直接作为图片附在本消息中，可直接查看"));
        let url = match &parts[1] {
            ApiContentPart::ImageUrl { image_url } => &image_url.url,
            other => panic!("expected image part, got {other:?}"),
        };
        assert_eq!(url, "data:image/png;base64,ZmFrZS1wbmc=");

        let text_only = build_messages(&session, "system", false);
        let text = text_only[1].content.as_text().unwrap();
        assert!(!text.contains("已直接作为图片附在本消息中"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn falls_back_to_text_when_image_file_is_missing() {
        let attachment = Attachment {
            id: "image-1".to_string(),
            name: "gone.png".to_string(),
            path: "/tmp/definitely-missing-minagent-image.png".to_string(),
            mime: "image/png".to_string(),
            size: 8,
            kind: "image".to_string(),
        };
        let mut session = Session::new("/tmp/ws");
        session.append_user_with_attachments("看图".to_string(), vec![attachment]);
        let messages = build_messages(&session, "system", true);
        let text = messages[1].content.as_text().unwrap();
        assert!(text.contains("gone.png"));
        assert!(text.contains("未直接附上的图片"));
    }
}
