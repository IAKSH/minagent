//! 本地媒体服务。
//!
//! 对话里引用的图片/视频/音频最终由 WebView 加载。这里不直接暴露 `file://`，
//! 也不用 Tauri 的 `asset://` 协议：Linux 上 `<video src="asset://...">` 依赖
//! Tauri 额外安装的 GStreamer 插件（tarball 分发包里没有），而普通
//! `http://127.0.0.1:<port>/...` 在各平台 WebView 都能直接播放，并且支持 Range
//! 请求（视频可以拖动进度条）。
//!
//! 安全边界：
//! - 只监听 `127.0.0.1` 的随机端口；
//! - 只有经过 `minagent_core::media::resolve_media_path` 校验、并由前端请求
//!   过的媒体文件才会被登记，URL 里带不可猜测的随机 token；
//! - 只允许 GET/HEAD，且只按登记表取文件，URL 路径不参与文件系统寻址。

use std::collections::HashMap;
use std::fs::File;
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;

use tiny_http::{Header, Method, Request, Response, Server, StatusCode};

use crate::error::{Error, Result};
use crate::media::{media_kind, MediaKind};

#[derive(Default)]
struct Routes {
    by_token: HashMap<String, PathBuf>,
    by_path: HashMap<PathBuf, String>,
}

/// 运行在后台线程里的 loopback 媒体服务。
pub struct MediaServer {
    addr: SocketAddr,
    routes: Arc<Mutex<Routes>>,
}

impl MediaServer {
    /// 启动服务（绑定 127.0.0.1 的随机端口）。
    pub fn start() -> Result<Self> {
        let server = Server::http("127.0.0.1:0")
            .map_err(|error| Error::Media(format!("无法启动本地媒体服务: {error}")))?;
        let addr = server
            .server_addr()
            .to_ip()
            .ok_or_else(|| Error::Media("本地媒体服务没有绑定到 IP 地址".to_string()))?;
        let routes = Arc::new(Mutex::new(Routes::default()));
        let thread_routes = routes.clone();
        thread::Builder::new()
            .name("minagent-media-server".to_string())
            .spawn(move || {
                for request in server.incoming_requests() {
                    handle(request, &thread_routes);
                }
            })
            .map_err(|error| Error::Media(format!("无法启动媒体服务线程: {error}")))?;
        Ok(Self { addr, routes })
    }

    /// 登记一个已经校验过的媒体文件，返回 WebView 可加载的 URL。
    ///
    /// 同一路径重复登记会复用同一个 token。
    pub fn register(&self, path: &Path) -> Result<String> {
        if media_kind(path).is_none() {
            return Err(Error::Media(format!(
                "不是可展示的媒体文件: {}",
                path.display()
            )));
        }
        let mut routes = self
            .routes
            .lock()
            .map_err(|_| Error::Media("媒体路由状态已损坏".to_string()))?;
        let token = match routes.by_path.get(path) {
            Some(token) => token.clone(),
            None => {
                let token = uuid::Uuid::new_v4().simple().to_string();
                routes.by_token.insert(token.clone(), path.to_path_buf());
                routes.by_path.insert(path.to_path_buf(), token.clone());
                token
            }
        };
        Ok(format!(
            "http://{}/m/{}/{}",
            self.addr,
            token,
            url_file_name(path)
        ))
    }
}

impl std::fmt::Debug for MediaServer {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("MediaServer")
            .field("addr", &self.addr)
            .finish()
    }
}

fn url_file_name(path: &Path) -> String {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .unwrap_or("media");
    name.chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_') {
                character
            } else {
                '_'
            }
        })
        .collect()
}

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name.as_bytes(), value.as_bytes().to_vec()).expect("valid header")
}

fn content_type(path: &Path) -> &'static str {
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match (media_kind(path), extension.as_str()) {
        (Some(MediaKind::Image), "svg") => "image/svg+xml",
        (Some(MediaKind::Image), "ico") => "image/x-icon",
        (Some(MediaKind::Image), _) => match extension.as_str() {
            "jpg" | "jpeg" => "image/jpeg",
            "gif" => "image/gif",
            "webp" => "image/webp",
            "avif" => "image/avif",
            "bmp" => "image/bmp",
            _ => "image/png",
        },
        (Some(MediaKind::Video), "webm") => "video/webm",
        (Some(MediaKind::Video), "ogv") => "video/ogg",
        (Some(MediaKind::Video), "mov") => "video/quicktime",
        (Some(MediaKind::Video), "mkv") => "video/x-matroska",
        (Some(MediaKind::Video), "avi") => "video/x-msvideo",
        (Some(MediaKind::Video), "m4v") => "video/x-m4v",
        (Some(MediaKind::Video), _) => "video/mp4",
        (Some(MediaKind::Audio), "wav") => "audio/wav",
        (Some(MediaKind::Audio), "m4a") => "audio/mp4",
        (Some(MediaKind::Audio), "aac") => "audio/aac",
        (Some(MediaKind::Audio), "flac") => "audio/flac",
        (Some(MediaKind::Audio), "ogg" | "oga" | "opus") => "audio/ogg",
        (Some(MediaKind::Audio), _) => "audio/mpeg",
        _ => "application/octet-stream",
    }
}

#[derive(Debug, PartialEq, Eq)]
enum ByteRange {
    /// 没有 Range 头（或无法解析），返回完整文件。
    Full,
    /// `[start, end]`，两端都包含。
    Partial(u64, u64),
    /// Range 起点越界。
    Unsatisfiable,
}

fn parse_range(value: Option<&str>, len: u64) -> ByteRange {
    let Some(value) = value else {
        return ByteRange::Full;
    };
    let Some(spec) = value.trim().strip_prefix("bytes=") else {
        return ByteRange::Full;
    };
    // 只支持单段 Range；多段请求退化为第一段（媒体播放器不会发多段）。
    let Some((start, end)) = spec.split(',').next().unwrap_or("").split_once('-') else {
        return ByteRange::Full;
    };
    let (start, end) = (start.trim(), end.trim());
    if len == 0 {
        return ByteRange::Unsatisfiable;
    }
    if start.is_empty() {
        let Ok(suffix) = end.parse::<u64>() else {
            return ByteRange::Full;
        };
        if suffix == 0 {
            return ByteRange::Unsatisfiable;
        }
        let start = len.saturating_sub(suffix.min(len));
        return ByteRange::Partial(start, len - 1);
    }
    let Ok(start) = start.parse::<u64>() else {
        return ByteRange::Full;
    };
    if start >= len {
        return ByteRange::Unsatisfiable;
    }
    let end = if end.is_empty() {
        len - 1
    } else {
        match end.parse::<u64>() {
            Ok(end) => end.min(len - 1),
            Err(_) => return ByteRange::Full,
        }
    };
    if end < start {
        return ByteRange::Unsatisfiable;
    }
    ByteRange::Partial(start, end)
}

fn respond_plain(request: Request, status: StatusCode, message: &str) {
    let headers = vec![header("Content-Type", "text/plain; charset=utf-8")];
    let body = message.as_bytes().to_vec();
    let length = body.len();
    let _ = request.respond(Response::new(
        status,
        headers,
        Cursor::new(body),
        Some(length),
        None,
    ));
}

fn handle(request: Request, routes: &Arc<Mutex<Routes>>) {
    if !matches!(request.method(), Method::Get | Method::Head) {
        respond_plain(request, StatusCode(405), "method not allowed");
        return;
    }

    let token = request
        .url()
        .trim_start_matches('/')
        .strip_prefix("m/")
        .and_then(|rest| rest.split(|character| character == '/' || character == '?').next())
        .filter(|token| !token.is_empty())
        .map(str::to_string);

    let path = token.and_then(|token| {
        routes
            .lock()
            .ok()
            .and_then(|routes| routes.by_token.get(&token).cloned())
    });
    let Some(path) = path else {
        respond_plain(request, StatusCode(404), "not found");
        return;
    };

    let file = match File::open(&path) {
        Ok(file) => file,
        Err(_) => {
            respond_plain(request, StatusCode(404), "not found");
            return;
        }
    };
    let len = match file.metadata() {
        Ok(metadata) if metadata.is_file() => metadata.len(),
        _ => {
            respond_plain(request, StatusCode(404), "not found");
            return;
        }
    };
    let range_header = request
        .headers()
        .iter()
        .find(|header| header.field.equiv("range"))
        .map(|header| header.value.as_str().to_string());

    let (status, start, end) = match parse_range(range_header.as_deref(), len) {
        ByteRange::Full => (StatusCode(200), 0, len.saturating_sub(1)),
        ByteRange::Partial(start, end) => (StatusCode(206), start, end),
        ByteRange::Unsatisfiable => {
            let headers = vec![header("Content-Range", &format!("bytes */{len}"))];
            let _ = request.respond(Response::new(
                StatusCode(416),
                headers,
                Cursor::new(Vec::new()),
                Some(0),
                None,
            ));
            return;
        }
    };

    let content_length = end.saturating_sub(start) + 1;
    let mut headers = vec![
        header("Content-Type", content_type(&path)),
        header("Accept-Ranges", "bytes"),
        header("Cache-Control", "no-store"),
        header("X-Content-Type-Options", "nosniff"),
    ];
    if status.0 == 206 {
        headers.push(header(
            "Content-Range",
            &format!("bytes {start}-{end}/{len}"),
        ));
    }

    let mut file = file;
    let _ = file.seek(SeekFrom::Start(start));
    let body: Box<dyn Read + Send> = Box::new(file.take(content_length));
    let _ = request.respond(Response::new(
        status,
        headers,
        body,
        Some(content_length as usize),
        None,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::net::TcpStream;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let dir =
                std::env::temp_dir().join(format!("minagent-media-server-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&dir).expect("create temp dir");
            Self(dir)
        }

        fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
            let path = self.0.join(name);
            std::fs::write(&path, bytes).expect("write file");
            path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    struct HttpResponse {
        status: u16,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    }

    impl HttpResponse {
        fn header(&self, name: &str) -> Option<&str> {
            self.headers
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.as_str())
        }
    }

    fn get(url: &str, extra_headers: &[(&str, &str)]) -> HttpResponse {
        let without_scheme = url.strip_prefix("http://").expect("http url");
        let (authority, path) = match without_scheme.split_once('/') {
            Some((authority, path)) => (authority, format!("/{path}")),
            None => (without_scheme, "/".to_string()),
        };
        let mut stream = TcpStream::connect(authority).expect("connect");
        let mut request = format!(
            "GET {path} HTTP/1.1\r\nHost: {authority}\r\nConnection: close\r\n"
        );
        for (name, value) in extra_headers {
            request.push_str(&format!("{name}: {value}\r\n"));
        }
        request.push_str("\r\n");
        stream.write_all(request.as_bytes()).expect("write request");

        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).expect("read response");
        let split = raw
            .windows(4)
            .position(|window| window == b"\r\n\r\n")
            .expect("header terminator");
        let head = String::from_utf8_lossy(&raw[..split]).to_string();
        let body = raw[split + 4..].to_vec();
        let mut lines = head.split("\r\n");
        let status_line = lines.next().unwrap_or_default();
        let status = status_line
            .split_whitespace()
            .nth(1)
            .and_then(|value| value.parse::<u16>().ok())
            .expect("status code");
        let headers = lines
            .filter_map(|line| line.split_once(':'))
            .map(|(name, value)| (name.trim().to_string(), value.trim().to_string()))
            .collect();
        HttpResponse {
            status,
            headers,
            body,
        }
    }

    #[test]
    fn serves_registered_media() {
        let server = MediaServer::start().expect("start server");
        let dir = TempDir::new();
        let path = dir.write("dot.png", b"png-bytes");
        let url = server.register(&path).expect("register");
        let response = get(&url, &[]);
        assert_eq!(response.status, 200);
        assert_eq!(response.header("content-type"), Some("image/png"));
        assert_eq!(response.header("accept-ranges"), Some("bytes"));
        assert_eq!(response.body, b"png-bytes");
    }

    #[test]
    fn supports_range_requests() {
        let server = MediaServer::start().expect("start server");
        let dir = TempDir::new();
        let path = dir.write("clip.mp4", b"0123456789");
        let url = server.register(&path).expect("register");

        let partial = get(&url, &[("Range", "bytes=2-5")]);
        assert_eq!(partial.status, 206);
        assert_eq!(partial.header("content-range"), Some("bytes 2-5/10"));
        assert_eq!(partial.body, b"2345");

        let open_ended = get(&url, &[("Range", "bytes=7-")]);
        assert_eq!(open_ended.status, 206);
        assert_eq!(open_ended.body, b"789");

        let suffix = get(&url, &[("Range", "bytes=-3")]);
        assert_eq!(suffix.status, 206);
        assert_eq!(suffix.header("content-range"), Some("bytes 7-9/10"));
        assert_eq!(suffix.body, b"789");

        let invalid = get(&url, &[("Range", "bytes=99-")]);
        assert_eq!(invalid.status, 416);
        assert_eq!(invalid.header("content-range"), Some("bytes */10"));
    }

    #[test]
    fn unknown_token_is_404() {
        let server = MediaServer::start().expect("start server");
        let response = get(&format!("http://{}/m/deadbeef/x.png", server.addr), &[]);
        assert_eq!(response.status, 404);
    }

    #[test]
    fn rejects_non_media_files() {
        let server = MediaServer::start().expect("start server");
        let dir = TempDir::new();
        let path = dir.write("notes.txt", b"text");
        assert!(server.register(&path).is_err());
    }

    #[test]
    fn reuses_token_for_same_path() {
        let server = MediaServer::start().expect("start server");
        let dir = TempDir::new();
        let path = dir.write("same.webm", b"webm");
        assert_eq!(
            server.register(&path).expect("first"),
            server.register(&path).expect("second")
        );
    }
}
