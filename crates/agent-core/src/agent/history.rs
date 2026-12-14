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
            Role::User => messages.push(ApiMessage::user(message.content.clone())),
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
        }
    }
    messages
}

