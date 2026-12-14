use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Emitter};

pub const CHANNEL: &str = "agent://event";

pub fn emit<T>(app: &AppHandle, event: &T)
where
    T: Serialize + Clone,
{
    let _ = app.emit(CHANNEL, event.clone());
}

pub fn emit_value(app: &AppHandle, value: Value) {
    let _ = app.emit(CHANNEL, value);
}

