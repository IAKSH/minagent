//! Rust SDK for writing MinAgent native plugins.
//!
//! ```ignore
//! use minagent_plugin_sdk::{export, Host, Info, Plugin, Value};
//! #[derive(Default)]
//! struct Hello;
//! impl Plugin for Hello {
//!   fn invoke(&mut self, tool: &str, _args: Value) -> Result<Value, String> {
//!     Ok(minagent_plugin_sdk::json!({"tool": tool}))
//!   }
//! }
//! export!(Hello);
//! ```

use std::ffi::CString;

use serde::{Deserialize, Serialize};

pub use minagent_plugin_abi as abi;
pub use minagent_plugin_abi::ui::*;
pub use serde_json;
pub use serde_json::{json, Value};

use minagent_plugin_abi::{HostApi, MAX_UI_JSON_BYTES, RET_BUFFER_TOO_SMALL, RET_INTERNAL};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Info {
    pub plugin_dir: String,
    pub config_dir: String,
    pub data_dir: String,
    pub workspace: String,
    pub app_version: String,
    pub platform: String,
    pub arch: String,
}

/// Safe wrapper over the host callback table. Cheap to copy and safe to move
/// into plugin-owned threads (the ABI guarantees thread-safe callbacks).
#[derive(Clone, Copy)]
pub struct Host {
    api: HostApi,
}

unsafe impl Send for Host {}
unsafe impl Sync for Host {}

impl Host {
    /// # Safety
    /// `api` must point to a valid `HostApi` for the lifetime of the plugin.
    pub unsafe fn from_raw(api: *const HostApi) -> Self {
        Self { api: *api }
    }

    pub fn log(&self, level: i32, message: &str) {
        let Some(log) = self.api.log else { return };
        let Ok(message) = CString::new(message.replace('\0', "")) else {
            return;
        };
        unsafe { log(self.api.user_data, level, message.as_ptr()) };
    }

    pub fn ui_json(&self, json: &str) {
        if json.len() > MAX_UI_JSON_BYTES {
            self.log(2, "UI 更新过大，已丢弃");
            return;
        }
        let Some(ui) = self.api.ui else { return };
        let Ok(json) = CString::new(json.replace('\0', "")) else {
            return;
        };
        unsafe { ui(self.api.user_data, json.as_ptr()) };
    }

    pub fn ui(&self, update: impl Serialize) {
        match serde_json::to_string(&update) {
            Ok(json) => self.ui_json(&json),
            Err(error) => self.log(2, &format!("序列化 UI 更新失败: {error}")),
        }
    }

    pub fn is_cancelled(&self) -> bool {
        let Some(is_cancelled) = self.api.is_cancelled else { return false };
        unsafe { is_cancelled(self.api.user_data) != 0 }
    }

    pub fn set_status(&self, text: &str) {
        self.ui(json!({ "op": "set_status", "text": text }));
    }

    pub fn notify(&self, level: &str, message: &str) {
        self.ui(json!({ "op": "notify", "level": level, "message": message }));
    }

    pub fn set_page(&self, page: PageSpec) {
        self.ui(json!({ "op": "set_page", "page": page }));
    }
}

pub trait Plugin: Send + Default + 'static {
    fn init(&mut self, _host: &Host, _info: &Info) -> Result<(), String> {
        Ok(())
    }

    fn invoke(&mut self, tool: &str, args: Value) -> Result<Value, String>;
}

/// # Safety
/// Caller must provide valid pointers and a writable output buffer.
pub unsafe fn write_out(
    bytes: &[u8],
    out: *mut u8,
    out_cap: usize,
    out_len: *mut usize,
    success_code: i32,
) -> i32 {
    if out_len.is_null() {
        return RET_INTERNAL;
    }
    *out_len = bytes.len();
    if out.is_null() || out_cap < bytes.len() {
        return RET_BUFFER_TOO_SMALL;
    }
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), out, bytes.len());
    success_code
}

#[macro_export]
macro_rules! export {
    ($plugin:ty) => {
        static MINAGENT_HOST: ::std::sync::OnceLock<$crate::Host> = ::std::sync::OnceLock::new();
        static MINAGENT_PLUGIN: ::std::sync::OnceLock<::std::sync::Mutex<$plugin>> =
            ::std::sync::OnceLock::new();

        #[no_mangle]
        pub extern "C" fn minagent_plugin_abi_version() -> u32 {
            $crate::abi::ABI_VERSION
        }

        #[no_mangle]
        pub unsafe extern "C" fn minagent_plugin_init(
            host: *const $crate::abi::HostApi,
            info_json: *const ::std::os::raw::c_char,
        ) -> i32 {
            let outcome = ::std::panic::catch_unwind(::std::panic::AssertUnwindSafe(
                || -> Result<(), String> {
                    if host.is_null() {
                        return Err("host pointer is null".to_string());
                    }
                    let api = &*host;
                    if api.abi_version != $crate::abi::ABI_VERSION {
                        return Err(format!(
                            "ABI 不匹配：插件 {}，宿主 {}",
                            $crate::abi::ABI_VERSION,
                            api.abi_version
                        ));
                    }
                    let host = $crate::Host::from_raw(host);
                    let info: $crate::Info = if info_json.is_null() {
                        $crate::Info::default()
                    } else {
                        let text = ::std::ffi::CStr::from_ptr(info_json).to_string_lossy();
                        $crate::serde_json::from_str(&text).unwrap_or_default()
                    };
                    let mut plugin: $plugin = ::std::default::Default::default();
                    plugin.init(&host, &info)?;
                    let _ = MINAGENT_HOST.set(host);
                    MINAGENT_PLUGIN
                        .set(::std::sync::Mutex::new(plugin))
                        .map_err(|_| "插件已初始化".to_string())?;
                    Ok(())
                },
            ));
            match outcome {
                Ok(Ok(())) => 0,
                Ok(Err(error)) => {
                    eprintln!("[minagent-plugin] init failed: {error}");
                    1
                }
                Err(_) => {
                    eprintln!("[minagent-plugin] init panicked");
                    4
                }
            }
        }

        #[no_mangle]
        pub unsafe extern "C" fn minagent_plugin_invoke(
            tool: *const ::std::os::raw::c_char,
            args_json: *const ::std::os::raw::c_char,
            out: *mut u8,
            out_cap: usize,
            out_len: *mut usize,
        ) -> i32 {
            let outcome = ::std::panic::catch_unwind(::std::panic::AssertUnwindSafe(
                || -> Result<Vec<u8>, String> {
                    if tool.is_null() || args_json.is_null() {
                        return Err("参数指针为空".to_string());
                    }
                    let tool = ::std::ffi::CStr::from_ptr(tool)
                        .to_str()
                        .map_err(|error| error.to_string())?
                        .to_string();
                    let args_text = ::std::ffi::CStr::from_ptr(args_json).to_string_lossy();
                    let args: $crate::Value = if args_text.trim().is_empty() {
                        $crate::json!({})
                    } else {
                        $crate::serde_json::from_str(&args_text)
                            .map_err(|error| format!("参数不是合法 JSON: {error}"))?
                    };
                    let Some(plugin_lock) = MINAGENT_PLUGIN.get() else {
                        return Err("插件未初始化".to_string());
                    };
                    let mut plugin = plugin_lock
                        .lock()
                        .map_err(|_| "插件锁已中毒".to_string())?;
                    let value = plugin.invoke(&tool, args)?;
                    $crate::serde_json::to_vec(&value).map_err(|error| error.to_string())
                },
            ));
            match outcome {
                Ok(Ok(bytes)) => {
                    $crate::write_out(&bytes, out, out_cap, out_len, $crate::abi::RET_OK)
                }
                Ok(Err(error)) => $crate::write_out(
                    error.as_bytes(),
                    out,
                    out_cap,
                    out_len,
                    $crate::abi::RET_ERROR,
                ),
                Err(_) => $crate::write_out(
                    b"plugin panicked",
                    out,
                    out_cap,
                    out_len,
                    $crate::abi::RET_INTERNAL,
                ),
            }
        }

        #[no_mangle]
        pub extern "C" fn minagent_plugin_shutdown() -> i32 {
            0
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use minagent_plugin_abi::RET_OK;

    #[test]
    fn info_defaults() {
        let info: Info = serde_json::from_str("{}").unwrap();
        assert!(info.plugin_dir.is_empty());
    }

    #[test]
    fn write_out_reports_needed_size() {
        let mut len = 0usize;
        let code = unsafe { write_out(b"hello", std::ptr::null_mut(), 0, &mut len, RET_OK) };
        assert_eq!(code, RET_BUFFER_TOO_SMALL);
        assert_eq!(len, 5);
        let mut buffer = [0u8; 8];
        let code = unsafe { write_out(b"hello", buffer.as_mut_ptr(), buffer.len(), &mut len, RET_OK) };
        assert_eq!(code, RET_OK);
        assert_eq!(&buffer[..5], b"hello");
    }
}
