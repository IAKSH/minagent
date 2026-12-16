use std::ffi::{c_char, c_void, CStr, CString};
use std::mem::ManuallyDrop;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use libloading::Library;
use serde::Serialize;
use serde_json::Value;

use minagent_plugin_abi::{
    AbiVersionFn, HostApi, InitFn, InvokeFn, ShutdownFn, UiUpdate, ABI_VERSION,
    FIRST_BUFFER_BYTES, MAX_PLUGIN_FILE_BYTES, MAX_RESULT_BYTES, RET_BUFFER_TOO_SMALL,
    RET_ERROR, RET_INTERNAL, RET_OK, RET_UNKNOWN_TOOL,
};

use crate::manifest::PluginManifest;
use crate::{PluginError, Result};

#[derive(Clone, Debug, Serialize)]
pub struct PluginRuntimeInfo {
    pub plugin_dir: String,
    pub config_dir: String,
    pub data_dir: String,
    pub workspace: String,
    pub app_version: String,
    pub platform: String,
    pub arch: String,
}

pub trait HostHooks: Send + Sync {
    fn log(&self, level: i32, message: &str);
    fn ui(&self, update: UiUpdate);
}

struct HostContext {
    hooks: Arc<dyn HostHooks>,
    /// 当前插件调用自己的取消标记；同一插件的调用由 `call_lock` 串行化。
    cancel: Mutex<Arc<AtomicBool>>,
}

pub struct NativePlugin {
    // Intentionally never unloaded: the plugin may still own running threads.
    library: ManuallyDrop<Library>,
    invoke_fn: InvokeFn,
    shutdown_fn: ShutdownFn,
    context: Box<HostContext>,
    // Keeps the callback table address valid even if a C plugin stores it.
    _api: Box<HostApi>,
    call_lock: Mutex<()>,
    path: PathBuf,
}

unsafe impl Send for NativePlugin {}
unsafe impl Sync for NativePlugin {}

unsafe extern "C" fn host_log(user_data: *mut c_void, level: i32, message: *const c_char) {
    let _ = std::panic::catch_unwind(|| {
        if user_data.is_null() || message.is_null() {
            return;
        }
        let context = &*(user_data as *const HostContext);
        let text = CStr::from_ptr(message).to_string_lossy();
        context.hooks.log(level, &text);
    });
}

unsafe extern "C" fn host_ui(user_data: *mut c_void, event_json: *const c_char) {
    let _ = std::panic::catch_unwind(|| {
        if user_data.is_null() || event_json.is_null() {
            return;
        }
        let context = &*(user_data as *const HostContext);
        let text = CStr::from_ptr(event_json).to_string_lossy();
        match minagent_plugin_abi::ui::parse_ui_update(&text) {
            Ok(update) => context.hooks.ui(update),
            Err(error) => context.hooks.log(2, &format!("非法 UI 更新: {error}")),
        }
    });
}

unsafe extern "C" fn host_is_cancelled(user_data: *mut c_void) -> i32 {
    if user_data.is_null() {
        return 0;
    }
    std::panic::catch_unwind(|| {
        let context = &*(user_data as *const HostContext);
        let cancelled = context
            .cancel
            .lock()
            .map(|flag| flag.load(Ordering::SeqCst))
            .unwrap_or(false);
        i32::from(cancelled)
    })
    .unwrap_or(0)
}

impl NativePlugin {
    pub fn load(
        plugin_dir: &Path,
        manifest: &PluginManifest,
        hooks: Arc<dyn HostHooks>,
        info: &PluginRuntimeInfo,
    ) -> Result<Self> {
        let path = manifest.library_path(plugin_dir)?.ok_or_else(|| {
            PluginError::NotSupported(format!(
                "插件 {} 没有适用于当前平台/架构的动态库（期望 {} / {}）",
                manifest.id,
                std::env::consts::OS,
                std::env::consts::ARCH
            ))
        })?;
        let metadata = std::fs::metadata(&path)?;
        if metadata.len() > MAX_PLUGIN_FILE_BYTES {
            return Err(PluginError::Manifest(format!(
                "动态库过大（{} 字节）",
                metadata.len()
            )));
        }

        #[cfg(target_os = "android")]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o444));
        }

        let library = unsafe { Library::new(&path) }.map_err(|error| {
            PluginError::Library(format!("加载 {} 失败: {error}", path.display()))
        })?;
        let abi_version_fn: libloading::Symbol<AbiVersionFn> =
            unsafe { library.get(b"minagent_plugin_abi_version\0") }.map_err(|error| {
                PluginError::Library(format!("缺少 minagent_plugin_abi_version: {error}"))
            })?;
        let abi_version_fn = *abi_version_fn;
        let abi_version = unsafe { abi_version_fn() };
        if abi_version != ABI_VERSION {
            return Err(PluginError::Abi(format!(
                "插件 ABI {abi_version} 与宿主 ABI {ABI_VERSION} 不匹配"
            )));
        }
        let init_fn: libloading::Symbol<InitFn> =
            unsafe { library.get(b"minagent_plugin_init\0") }.map_err(|error| {
                PluginError::Library(format!("缺少 minagent_plugin_init: {error}"))
            })?;
        let invoke_fn: libloading::Symbol<InvokeFn> =
            unsafe { library.get(b"minagent_plugin_invoke\0") }.map_err(|error| {
                PluginError::Library(format!("缺少 minagent_plugin_invoke: {error}"))
            })?;
        let shutdown_fn: libloading::Symbol<ShutdownFn> =
            unsafe { library.get(b"minagent_plugin_shutdown\0") }.map_err(|error| {
                PluginError::Library(format!("缺少 minagent_plugin_shutdown: {error}"))
            })?;
        let invoke_fn = *invoke_fn;
        let shutdown_fn = *shutdown_fn;
        let init_fn = *init_fn;

        let mut context = Box::new(HostContext {
            hooks,
            cancel: Mutex::new(Arc::new(AtomicBool::new(false))),
        });
        let user_data = (&mut *context as *mut HostContext) as *mut c_void;
        let api = Box::new(HostApi {
            abi_version: ABI_VERSION,
            user_data,
            log: Some(host_log),
            ui: Some(host_ui),
            is_cancelled: Some(host_is_cancelled),
        });
        let info_json = CString::new(serde_json::to_string(info)?)
            .map_err(|error| PluginError::Internal(error.to_string()))?;
        let init_code = unsafe { init_fn(&*api, info_json.as_ptr()) };
        if init_code != 0 {
            return Err(PluginError::Internal(format!(
                "插件初始化失败（返回码 {init_code}）"
            )));
        }

        Ok(Self {
            library: ManuallyDrop::new(library),
            invoke_fn,
            shutdown_fn,
            context,
            _api: api,
            call_lock: Mutex::new(()),
            path,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 同一插件的调用会排队执行；`cancel` 只影响本次调用，可被宿主线程置位。
    pub fn invoke(
        &self,
        tool: &str,
        args: &Value,
        cancel: Arc<AtomicBool>,
    ) -> Result<Value> {
        let _guard = self.call_lock.lock().unwrap_or_else(|error| error.into_inner());
        if cancel.load(Ordering::SeqCst) {
            return Err(PluginError::Tool("插件调用已取消".to_string()));
        }
        *self
            .context
            .cancel
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = cancel;
        let tool_c = CString::new(tool)
            .map_err(|error| PluginError::Internal(format!("工具名非法: {error}")))?;
        let args_c = CString::new(serde_json::to_string(args)?)
            .map_err(|error| PluginError::Internal(format!("参数序列化失败: {error}")))?;

        let mut capacity = FIRST_BUFFER_BYTES;
        loop {
            let mut buffer = vec![0u8; capacity];
            let mut needed = 0usize;
            let code = unsafe {
                (self.invoke_fn)(
                    tool_c.as_ptr(),
                    args_c.as_ptr(),
                    buffer.as_mut_ptr(),
                    buffer.len(),
                    &mut needed,
                )
            };
            match code {
                RET_OK => {
                    buffer.truncate(needed.min(buffer.len()));
                    return decode_result(&buffer);
                }
                RET_BUFFER_TOO_SMALL => {
                    if needed > capacity && needed <= MAX_RESULT_BYTES {
                        capacity = needed;
                        continue;
                    }
                    return Err(PluginError::Internal(format!(
                        "插件返回结果过大或长度非法（{needed} 字节）"
                    )));
                }
                RET_ERROR => {
                    buffer.truncate(needed.min(buffer.len()));
                    let message = String::from_utf8_lossy(&buffer).trim().to_string();
                    return Err(PluginError::Tool(if message.is_empty() {
                        "插件返回未知错误".to_string()
                    } else {
                        message
                    }));
                }
                RET_UNKNOWN_TOOL => return Err(PluginError::NotFound(tool.to_string())),
                RET_INTERNAL => {
                    return Err(PluginError::Internal("插件内部错误/panic".to_string()))
                }
                other => {
                    return Err(PluginError::Internal(format!(
                        "插件返回未知状态码 {other}"
                    )))
                }
            }
        }
    }
}

fn decode_result(bytes: &[u8]) -> Result<Value> {
    if bytes.is_empty() {
        return Ok(Value::Null);
    }
    match serde_json::from_slice::<Value>(bytes) {
        Ok(value) => Ok(value),
        Err(_) => Ok(Value::String(String::from_utf8_lossy(bytes).to_string())),
    }
}

impl Drop for NativePlugin {
    fn drop(&mut self) {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = &self.context;
            let _ = &self._api;
            unsafe { (self.shutdown_fn)() };
        }));
        // Keep the library mapping alive (threads may still be running).
        let _ = &self.library;
    }
}
