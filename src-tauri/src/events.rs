use serde::Serialize;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter};
use uuid::Uuid;

pub const CHANNEL: &str = "agent://event";

pub fn emit_value(app: &AppHandle, value: Value) {
    let _ = app.emit(CHANNEL, value);
}

/// 给运行事件附上 `session_id`，前端按会话路由流式状态。
pub fn emit_session<T: Serialize>(app: &AppHandle, session_id: Uuid, event: &T) {
    let Ok(mut value) = serde_json::to_value(event) else {
        return;
    };
    if let Some(object) = value.as_object_mut() {
        object.insert("session_id".to_string(), json!(session_id));
    }
    emit_value(app, value);
}
