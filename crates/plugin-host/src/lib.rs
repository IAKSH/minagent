pub mod loader;
pub mod manifest;

pub use loader::{HostHooks, NativePlugin, PluginRuntimeInfo};
pub use manifest::{
    arch_name, library_file_name, platform_name, PluginManifest, ToolDecl, UiDecl,
};
pub use minagent_plugin_abi::ui::UiUpdate;

#[derive(Debug, thiserror::Error)]
pub enum PluginError {
    #[error("IO 错误: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON 错误: {0}")]
    Json(#[from] serde_json::Error),
    #[error("插件清单错误: {0}")]
    Manifest(String),
    #[error("当前平台不支持: {0}")]
    NotSupported(String),
    #[error("未找到: {0}")]
    NotFound(String),
    #[error("ABI 错误: {0}")]
    Abi(String),
    #[error("插件正忙")]
    Busy,
    #[error("插件错误: {0}")]
    Tool(String),
    #[error("动态库错误: {0}")]
    Library(String),
    #[error("内部错误: {0}")]
    Internal(String),
}

pub type Result<T> = std::result::Result<T, PluginError>;

