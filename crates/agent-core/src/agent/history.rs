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

    // 工具（read_image）返回的图片不能在 OpenAI 兼容的 tool 消息里直接内联，
    // 因此在连续的 tool 消息之后追加一条合成的 user 消息携带 image_url。
    // 图片本身持久化在 tool 消息的 attachments 中，每次构建请求时从磁盘重新读取。
    let mut pending_tool_images: Vec<(String, String)> = Vec::new();
    let mut pending_tool_image_bytes = 0u64;

    for message in &session.messages {
        if message.role != Role::Tool && !pending_tool_images.is_empty() {
            flush_tool_images(
                &mut messages,
                &mut pending_tool_images,
                &mut pending_tool_image_bytes,
            );
        }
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
            Role::Tool => {
                let mut content = message.content.clone();
                if !message.attachments.is_empty() {
                    if !supports_images {
                        content.push_str(
                            "\n（当前模型未开启图片输入，无法直接查看读取到的图片内容；\
如有需要，请提示用户在设置中为该模型开启「支持图片输入」。）",
                        );
                    } else {
                        for attachment in &message.attachments {
                            if !can_inline_image(attachment) {
                                content.push_str(&format!(
                                    "\n（附件 {} 不是可直接查看的图片格式，仅支持 PNG/JPEG/WebP/GIF。）",
                                    attachment.name
                                ));
                                continue;
                            }
                            let size = std::fs::metadata(&attachment.path)
                                .map(|metadata| metadata.len())
                                .unwrap_or(u64::MAX);
                            if pending_tool_image_bytes.saturating_add(size)
                                > MAX_INLINE_IMAGE_TOTAL_BYTES
                            {
                                content.push_str(&format!(
                                    "\n（图片 {} 超出本轮可直接附上的总大小限制，未内联；路径：{}）",
                                    attachment.name, attachment.path
                                ));
                                continue;
                            }
                            match inline_image_data_url(attachment) {
                                Some(url) => {
                                    pending_tool_image_bytes =
                                        pending_tool_image_bytes.saturating_add(size);
                                    pending_tool_images.push((attachment.name.clone(), url));
                                }
                                None => content.push_str(&format!(
                                    "\n（图片 {} 无法内联：文件缺失、过大或格式不受支持；路径：{}）",
                                    attachment.name, attachment.path
                                )),
                            }
                        }
                    }
                }
                messages.push(ApiMessage::tool(
                    message.tool_call_id.clone().unwrap_or_default(),
                    content,
                ));
            }
            Role::System => messages.push(ApiMessage::system(message.content.clone())),
        }
    }
    if !pending_tool_images.is_empty() {
        flush_tool_images(
            &mut messages,
            &mut pending_tool_images,
            &mut pending_tool_image_bytes,
        );
    }
    messages
}

fn flush_tool_images(
    messages: &mut Vec<ApiMessage>,
    pending: &mut Vec<(String, String)>,
    pending_bytes: &mut u64,
) {
    if pending.is_empty() {
        return;
    }
    let mut notice =
        String::from("以下图片由工具读取并自动附上（不是用户的新消息），请结合前面的工具结果继续分析：\n");
    for (name, _) in pending.iter() {
        notice.push_str(&format!("- {name}\n"));
    }
    let mut parts = Vec::with_capacity(pending.len() + 1);
    parts.push(ApiContentPart::text(notice));
    for (_, url) in pending.drain(..) {
        parts.push(ApiContentPart::image_url(url));
    }
    *pending_bytes = 0;
    messages.push(ApiMessage::user(parts));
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
        assert!(text.contains("图片用 read_image"));
    }

    #[test]
    fn tool_image_becomes_followup_user_message_with_image_url() {
        let dir =
            std::env::temp_dir().join(format!("minagent-history-tool-{}", Uuid::new_v4()));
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
        session.append_user("看看图片".to_string());
        session.append_assistant(
            String::new(),
            None,
            vec![crate::session::ToolCall {
                id: "call_1".to_string(),
                name: "read_image".to_string(),
                arguments: r#"{"path":"shot.png"}"#.to_string(),
            }],
        );
        session.append_tool_with_attachments("call_1", "已读取图片", false, vec![attachment]);

        let messages = build_messages(&session, "system", true);
        assert_eq!(messages.len(), 5);
        assert_eq!(messages[3].role, "tool");
        assert_eq!(messages[4].role, "user");
        let parts = match &messages[4].content {
            crate::llm::ApiContent::Parts(parts) => parts,
            other => panic!("expected content parts, got {other:?}"),
        };
        assert_eq!(parts.len(), 2);
        let text = match &parts[0] {
            ApiContentPart::Text { text } => text,
            other => panic!("expected text part, got {other:?}"),
        };
        assert!(text.contains("由工具读取"));
        assert!(text.contains("shot.png"));
        let url = match &parts[1] {
            ApiContentPart::ImageUrl { image_url } => &image_url.url,
            other => panic!("expected image part, got {other:?}"),
        };
        assert_eq!(url, "data:image/png;base64,ZmFrZS1wbmc=");

        let text_only = build_messages(&session, "system", false);
        assert_eq!(text_only.len(), 4);
        assert!(text_only[3]
            .content
            .as_text()
            .unwrap()
            .contains("未开启图片输入"));
        std::fs::remove_dir_all(&dir).ok();
    }
}
