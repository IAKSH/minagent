use thiserror::Error;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Error)]
pub enum Error {
    #[error("HTTP 请求失败: {0}")]
    Http(String),
    #[error("API 错误 ({status}): {message}")]
    Api { status: u16, message: String },
    #[error("IO 错误: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON 错误: {0}")]
    Json(#[from] serde_json::Error),
    #[error("请求已取消")]
    Canceled,
    #[error("配置错误: {0}")]
    Config(String),
    #[error("工具错误: {0}")]
    Tool(String),
    #[error("上下文错误: {0}")]
    Context(String),
    #[error("未找到: {0}")]
    NotFound(String),
    #[error("会话错误: {0}")]
    Session(String),
    #[error("媒体错误: {0}")]
    Media(String),
    #[error("记忆检索错误: {0}")]
    Memory(String),
}

impl From<reqwest::Error> for Error {
    fn from(error: reqwest::Error) -> Self {
        let message = if error.is_timeout() {
            format!("请求超时 ({error})")
        } else if error.is_connect() {
            format!("无法连接 ({error})")
        } else {
            error.to_string()
        };
        Error::Http(message)
    }
}
