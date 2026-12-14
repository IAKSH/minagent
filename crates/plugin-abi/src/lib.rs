//! C ABI shared by MinAgent and native plugins.
//!
//! Plugins are `cdylib`s exposing the symbols below. Only C-compatible types
//! and UTF-8 JSON cross the boundary; Rust ABI is never relied upon.

use std::os::raw::{c_char, c_void};

pub const ABI_VERSION: u32 = 1;

pub const RET_OK: i32 = 0;
pub const RET_ERROR: i32 = 1;
pub const RET_BUFFER_TOO_SMALL: i32 = 2;
pub const RET_UNKNOWN_TOOL: i32 = 3;
pub const RET_INTERNAL: i32 = 4;

pub const FIRST_BUFFER_BYTES: usize = 64 * 1024;
pub const MAX_RESULT_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_UI_JSON_BYTES: usize = 128 * 1024;
pub const MAX_PLUGIN_FILE_BYTES: u64 = 64 * 1024 * 1024;

pub const SLOTS: &[&str] = &[
    "sidebar_footer",
    "chat_header",
    "message_actions",
    "composer_toolbar",
    "settings_sections",
    "status_bar",
];

/// Host callback table passed to `minagent_plugin_init`.
///
/// Callbacks are valid until `minagent_plugin_shutdown` returns and may be
/// invoked from any thread owned by the plugin.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct HostApi {
    pub abi_version: u32,
    pub user_data: *mut c_void,
    pub log: Option<unsafe extern "C" fn(user_data: *mut c_void, level: i32, message: *const c_char)>,
    pub ui: Option<unsafe extern "C" fn(user_data: *mut c_void, event_json: *const c_char)>,
    pub is_cancelled: Option<unsafe extern "C" fn(user_data: *mut c_void) -> i32>,
}

pub type AbiVersionFn = unsafe extern "C" fn() -> u32;
pub type InitFn =
    unsafe extern "C" fn(host: *const HostApi, info_json: *const c_char) -> i32;
pub type InvokeFn = unsafe extern "C" fn(
    tool: *const c_char,
    args_json: *const c_char,
    out: *mut u8,
    out_cap: usize,
    out_len: *mut usize,
) -> i32;
pub type ShutdownFn = unsafe extern "C" fn() -> i32;

#[cfg(feature = "serde")]
pub mod ui {
    use serde::{Deserialize, Serialize};
    use serde_json::Value;

    use super::{MAX_UI_JSON_BYTES, SLOTS};

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    #[serde(tag = "op", rename_all = "snake_case")]
    pub enum UiUpdate {
        SetPage { page: PageSpec },
        RemovePage { page_id: String },
        SetSlot { slot: String, items: Vec<SlotItem> },
        SetStatus { text: String },
        Notify { level: String, message: String },
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct PageSpec {
        pub id: String,
        pub title: String,
        #[serde(default)]
        pub widgets: Vec<Widget>,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    #[serde(tag = "type", rename_all = "snake_case")]
    pub enum Widget {
        Text {
            text: String,
        },
        Markdown {
            markdown: String,
        },
        Table {
            columns: Vec<TableColumn>,
            rows: Vec<Value>,
        },
        List {
            items: Vec<ListItem>,
        },
        Kv {
            items: Vec<KvItem>,
        },
        Form {
            fields: Vec<FormField>,
            submit: FormSubmit,
        },
        Button {
            label: String,
            #[serde(default)]
            tool: Option<String>,
            #[serde(default)]
            args: Option<Value>,
            #[serde(default)]
            page: Option<String>,
        },
        Progress {
            value: f32,
            #[serde(default)]
            label: Option<String>,
        },
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct TableColumn {
        pub key: String,
        pub label: String,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct ListItem {
        pub title: String,
        #[serde(default)]
        pub subtitle: Option<String>,
        #[serde(default)]
        pub badge: Option<String>,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct KvItem {
        pub k: String,
        pub v: String,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct FormField {
        pub name: String,
        pub label: String,
        #[serde(default)]
        pub kind: FieldKind,
        #[serde(default)]
        pub placeholder: Option<String>,
        #[serde(default)]
        pub options: Vec<SelectOption>,
        #[serde(default)]
        pub value: Option<String>,
    }

    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum FieldKind {
        #[default]
        Text,
        Textarea,
        Number,
        Select,
        Checkbox,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct SelectOption {
        pub value: String,
        pub label: String,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct FormSubmit {
        pub label: String,
        pub tool: String,
        #[serde(default)]
        pub args: Option<Value>,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct SlotItem {
        pub id: String,
        pub label: String,
        #[serde(default)]
        pub tool: Option<String>,
        #[serde(default)]
        pub args: Option<Value>,
        #[serde(default)]
        pub page: Option<String>,
        #[serde(default)]
        pub order: i32,
    }

    pub fn parse_ui_update(json: &str) -> Result<UiUpdate, String> {
        if json.len() > MAX_UI_JSON_BYTES {
            return Err(format!("UI 更新过大（上限 {MAX_UI_JSON_BYTES} 字节）"));
        }
        let update: UiUpdate = serde_json::from_str(json).map_err(|error| error.to_string())?;
        validate_ui_update(&update)?;
        Ok(update)
    }

    pub fn validate_ui_update(update: &UiUpdate) -> Result<(), String> {
        match update {
            UiUpdate::SetPage { page } => {
                validate_id("page id", &page.id)?;
                validate_text("page title", &page.title, 100)?;
                if page.widgets.len() > 200 {
                    return Err("单页组件超过 200 个".to_string());
                }
                for widget in &page.widgets {
                    validate_widget(widget)?;
                }
            }
            UiUpdate::RemovePage { page_id } => validate_id("page id", page_id)?,
            UiUpdate::SetSlot { slot, items } => {
                if !SLOTS.contains(&slot.as_str()) {
                    return Err(format!("未知插槽: {slot}"));
                }
                if items.len() > 20 {
                    return Err("插槽项超过 20 个".to_string());
                }
                for item in items {
                    validate_id("slot item id", &item.id)?;
                    validate_text("slot label", &item.label, 80)?;
                    if let Some(tool) = &item.tool {
                        validate_tool_name(tool)?;
                    }
                    if let Some(page) = &item.page {
                        validate_id("page id", page)?;
                    }
                }
            }
            UiUpdate::SetStatus { text } => validate_text("status", text, 500)?,
            UiUpdate::Notify { level, message } => {
                if !matches!(level.as_str(), "info" | "warn" | "error") {
                    return Err(format!("未知通知级别: {level}"));
                }
                validate_text("notification", message, 2000)?;
            }
        }
        Ok(())
    }

    fn validate_widget(widget: &Widget) -> Result<(), String> {
        match widget {
            Widget::Text { text } => validate_text("text", text, 100_000),
            Widget::Markdown { markdown } => validate_text("markdown", markdown, 100_000),
            Widget::Table { columns, rows } => {
                if columns.is_empty() || columns.len() > 20 {
                    return Err("表格列数必须在 1..=20".to_string());
                }
                if rows.len() > 500 {
                    return Err("表格行数超过 500".to_string());
                }
                for column in columns {
                    validate_id("column key", &column.key)?;
                    validate_text("column label", &column.label, 80)?;
                }
                Ok(())
            }
            Widget::List { items } => {
                if items.len() > 200 {
                    return Err("列表项超过 200".to_string());
                }
                for item in items {
                    validate_text("list title", &item.title, 200)?;
                    if let Some(subtitle) = &item.subtitle {
                        validate_text("list subtitle", subtitle, 300)?;
                    }
                }
                Ok(())
            }
            Widget::Kv { items } => {
                if items.len() > 100 {
                    return Err("键值项超过 100".to_string());
                }
                for item in items {
                    validate_text("kv key", &item.k, 80)?;
                    validate_text("kv value", &item.v, 2000)?;
                }
                Ok(())
            }
            Widget::Form { fields, submit } => {
                if fields.is_empty() || fields.len() > 30 {
                    return Err("表单字段数必须在 1..=30".to_string());
                }
                for field in fields {
                    validate_id("field name", &field.name)?;
                    validate_text("field label", &field.label, 80)?;
                }
                validate_tool_name(&submit.tool)?;
                validate_text("submit label", &submit.label, 40)
            }
            Widget::Button { label, tool, page, .. } => {
                validate_text("button label", label, 80)?;
                if let Some(tool) = tool {
                    validate_tool_name(tool)?;
                }
                if let Some(page) = page {
                    validate_id("page id", page)?;
                }
                Ok(())
            }
            Widget::Progress { value, label } => {
                if !(0.0..=100.0).contains(value) {
                    return Err("进度必须在 0..=100".to_string());
                }
                if let Some(label) = label {
                    validate_text("progress label", label, 80)?;
                }
                Ok(())
            }
        }
    }

    fn validate_id(kind: &str, value: &str) -> Result<(), String> {
        let mut chars = value.chars();
        let Some(first) = chars.next() else {
            return Err(format!("{kind} 不能为空"));
        };
        if value.len() > 64 || !(first.is_ascii_alphanumeric()) {
            return Err(format!("非法 {kind}: {value}"));
        }
        if !chars.all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            return Err(format!("非法 {kind}: {value}"));
        }
        Ok(())
    }

    fn validate_tool_name(value: &str) -> Result<(), String> {
        let valid = !value.is_empty()
            && value.len() <= 40
            && value
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
        if valid {
            Ok(())
        } else {
            Err(format!("非法工具名: {value}"))
        }
    }

    fn validate_text(kind: &str, value: &str, max_chars: usize) -> Result<(), String> {
        if value.chars().count() > max_chars {
            return Err(format!("{kind} 过长（上限 {max_chars} 字符）"));
        }
        Ok(())
    }
}

#[cfg(feature = "serde")]
pub use ui::*;

#[cfg(test)]
mod tests {
    #[cfg(feature = "serde")]
    #[test]
    fn parses_and_validates_page_updates() {
        use super::ui::*;
        let json = r#"{"op":"set_page","page":{"id":"dashboard","title":"面板","widgets":[{"type":"progress","value":42,"label":"运行中"}]}}"#;
        let update = parse_ui_update(json).unwrap();
        assert!(matches!(update, UiUpdate::SetPage { .. }));
        let bad = r#"{"op":"set_slot","slot":"nope","items":[]}"#;
        assert!(parse_ui_update(bad).is_err());
        let bad_progress = r#"{"op":"set_page","page":{"id":"p","title":"t","widgets":[{"type":"progress","value":420}]}}"#;
        assert!(parse_ui_update(bad_progress).is_err());
    }
}
