//! 媒体路径解析：把对话里出现的图片/视频/音频引用映射到本机文件。
//!
//! 前端（Markdown 渲染）只负责展示，路径是否合法、相对路径基于哪个工作区、
//! 以及哪些扩展名可以作为媒体内联显示，都由这里在 Rust 侧决定。

use std::path::{Path, PathBuf};

/// 可以在对话中内联展示的媒体类型。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaKind {
    Image,
    Video,
    Audio,
}

impl MediaKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Image => "image",
            Self::Video => "video",
            Self::Audio => "audio",
        }
    }
}

const IMAGE_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "avif", "bmp", "svg", "ico",
];
const VIDEO_EXTENSIONS: &[&str] = &["mp4", "m4v", "webm", "ogv", "mov", "mkv", "avi"];
const AUDIO_EXTENSIONS: &[&str] = &["mp3", "wav", "m4a", "aac", "flac", "ogg", "oga", "opus"];

/// 按扩展名判断媒体类型（不访问文件系统）。
pub fn media_kind(path: &Path) -> Option<MediaKind> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    let extension = extension.as_str();
    if IMAGE_EXTENSIONS.contains(&extension) {
        Some(MediaKind::Image)
    } else if VIDEO_EXTENSIONS.contains(&extension) {
        Some(MediaKind::Video)
    } else if AUDIO_EXTENSIONS.contains(&extension) {
        Some(MediaKind::Audio)
    } else {
        None
    }
}

/// 把 Markdown / 消息里引用的媒体路径解析成已存在的本地文件。
///
/// - `~`、`~/...` 展开到用户主目录；
/// - 相对路径基于 `workspace`；
/// - 支持 `file://` URL 与百分号编码（`my%20picture.png`）；
/// - 只接受常见媒体扩展名，且目标必须是真实存在的普通文件。
///
/// 解析失败返回 `None`，由前端降级为普通文本展示，不产生错误弹窗。
pub fn resolve_media_path(workspace: &Path, raw: &str) -> Option<PathBuf> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    let candidate = strip_file_scheme(raw).unwrap_or_else(|| raw.to_string());

    // Markdown 链接经常把空格写成 %20，先按原文找，找不到再尝试解码一次。
    let mut attempts = vec![candidate.clone()];
    if let Some(decoded) = percent_decode(&candidate) {
        if decoded != candidate {
            attempts.push(decoded);
        }
    }

    for attempt in attempts {
        if media_kind(Path::new(&attempt)).is_none() {
            continue;
        }
        let path = crate::tools::resolve_path(workspace, &attempt);
        if let Ok(canonical) = path.canonicalize() {
            if canonical.is_file() {
                return Some(simplify_path(canonical));
            }
        }
    }
    None
}

/// 去掉 `file://` 前缀，并处理 Windows 盘符路径（`file:///C:/x.png`）。
fn strip_file_scheme(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    if bytes.len() < 7 || !bytes[..7].eq_ignore_ascii_case(b"file://") {
        return None;
    }
    let mut rest = &raw[7..];
    if let Some(stripped) = rest.strip_prefix("localhost") {
        rest = stripped;
    }
    let bytes = rest.as_bytes();
    // file:///C:/... -> C:/...
    if bytes.len() >= 3 && bytes[0] == b'/' && bytes[1].is_ascii_alphabetic() && bytes[2] == b':' {
        rest = &rest[1..];
    }
    Some(rest.to_string())
}

/// 解码百分号编码；没有 `%` 或解码结果不是合法 UTF-8 时返回 `None`。
fn percent_decode(value: &str) -> Option<String> {
    if !value.contains('%') {
        return None;
    }
    let bytes = value.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let high = (bytes[index + 1] as char).to_digit(16);
            let low = (bytes[index + 2] as char).to_digit(16);
            if let (Some(high), Some(low)) = (high, low) {
                out.push((high * 16 + low) as u8);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8(out).ok()
}

/// Windows 的 canonicalize 会返回 `\\?\C:\...`，WebView 无法直接用这个形式取文件。
#[cfg(windows)]
fn simplify_path(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    if let Some(rest) = text.strip_prefix(r"\\?\") {
        return PathBuf::from(rest);
    }
    path
}

#[cfg(not(windows))]
fn simplify_path(path: PathBuf) -> PathBuf {
    path
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("minagent-media-{}", uuid::Uuid::new_v4()));
            fs::create_dir_all(&dir).expect("create temp dir");
            Self(dir)
        }

        fn path(&self) -> &Path {
            &self.0
        }

        fn touch(&self, relative: &str) -> PathBuf {
            let path = self.0.join(relative);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).expect("create parent");
            }
            fs::write(&path, b"media").expect("write file");
            path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn detects_media_kind_by_extension() {
        assert_eq!(media_kind(Path::new("a.PNG")), Some(MediaKind::Image));
        assert_eq!(media_kind(Path::new("dir/clip.mp4")), Some(MediaKind::Video));
        assert_eq!(media_kind(Path::new("sound.flac")), Some(MediaKind::Audio));
        assert_eq!(media_kind(Path::new("notes.txt")), None);
        assert_eq!(media_kind(Path::new("no-extension")), None);
    }

    #[test]
    fn resolves_relative_path_against_workspace() {
        let dir = TempDir::new();
        let file = dir.touch("shots/plot.png");
        let resolved = resolve_media_path(dir.path(), "shots/plot.png").expect("resolved");
        assert_eq!(resolved, simplify_path(file.canonicalize().unwrap()));
    }

    #[test]
    fn resolves_absolute_path_and_file_url() {
        let dir = TempDir::new();
        let file = dir.touch("clip.webm");
        let canonical = simplify_path(file.canonicalize().unwrap());

        let absolute = resolve_media_path(dir.path(), &file.to_string_lossy()).expect("absolute");
        assert_eq!(absolute, canonical);

        let raw = format!("file://{}", file.to_string_lossy());
        let from_url = resolve_media_path(dir.path(), &raw).expect("file url");
        assert_eq!(from_url, canonical);
    }

    #[test]
    fn resolves_percent_encoded_path() {
        let dir = TempDir::new();
        let file = dir.touch("my picture.png");
        let resolved = resolve_media_path(dir.path(), "my%20picture.png").expect("decoded");
        assert_eq!(resolved, simplify_path(file.canonicalize().unwrap()));
    }

    #[test]
    fn rejects_missing_non_media_and_directories() {
        let dir = TempDir::new();
        dir.touch("notes.txt");
        assert!(resolve_media_path(dir.path(), "missing.png").is_none());
        assert!(resolve_media_path(dir.path(), "notes.txt").is_none());
        assert!(resolve_media_path(dir.path(), "").is_none());
        assert!(resolve_media_path(dir.path(), ".").is_none());
    }
}
