//! Extraction of chat messages and workspace documents for indexing.

use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use uuid::Uuid;

use super::chunk::chunk_text;
use super::limits::{
    CHUNK_CHARS, CHUNK_OVERLAP, MAX_CHUNKS_PER_FILE, MAX_FILES_PER_WORKSPACE,
    MAX_TEXT_FILE_BYTES,
};
use super::store::{content_hash, mtime_ms};
use crate::error::{Error, Result};
use crate::session::{Role, Session};

const READ_WINDOW_CHARS: usize = 8_000;

const TEXT_EXTENSIONS: &[&str] = &[
    "md", "markdown", "txt", "rst", "csv", "json", "jsonl", "yaml", "yml", "toml", "ini",
    "cfg", "conf", "log", "xml", "html", "htm", "css", "js", "mjs", "cjs", "ts", "tsx",
    "jsx", "py", "rs", "go", "java", "kt", "kts", "c", "h", "cc", "cpp", "hpp", "cs", "rb",
    "php", "sh", "bash", "zsh", "sql", "tex", "bib",
];

const DOCUMENT_EXTENSIONS: &[&str] = &["pdf", "docx", "doc", "xlsx", "xls", "pptx", "ppt"];

const SKIPPED_DIRS: &[&str] = &["node_modules", "target", "dist", "build"];

#[derive(Clone, Debug)]
pub struct ExtractedMessage {
    pub message_id: Uuid,
    pub role: String,
    pub created_at: DateTime<Utc>,
    pub content_hash: String,
    pub chunks: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct ExtractedDocChunk {
    pub text: String,
    pub unit_key: Option<String>,
    pub unit_label: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ExtractedFile {
    pub format: String,
    pub chunks: Vec<ExtractedDocChunk>,
    pub truncated: bool,
}

#[derive(Clone, Debug)]
pub struct ScannedFile {
    pub relative_path: String,
    pub absolute_path: PathBuf,
    pub mtime_ms: i64,
    pub size: u64,
}

#[derive(Default)]
pub struct ScanResult {
    pub files: Vec<ScannedFile>,
    pub errors: Vec<String>,
    pub truncated: bool,
}

/// Extract visible user/assistant text from a session. System messages, hidden
/// continuation prompts, tool results, reasoning and attachments are excluded.
pub fn extract_session_messages(session: &Session) -> Vec<ExtractedMessage> {
    let mut messages = Vec::new();
    for message in &session.messages {
        if message.hidden || !matches!(message.role, Role::User | Role::Assistant) {
            continue;
        }
        if message.content.trim().is_empty() {
            continue;
        }
        let chunks = chunk_text(&message.content, CHUNK_CHARS, CHUNK_OVERLAP);
        if chunks.is_empty() {
            continue;
        }
        messages.push(ExtractedMessage {
            message_id: message.id,
            role: message.role.as_str().to_string(),
            created_at: message.created_at,
            content_hash: content_hash(&message.content),
            chunks,
        });
    }
    messages
}

pub fn is_supported_file(path: &Path) -> bool {
    let Some(extension) = extension_lower(path) else {
        return false;
    };
    DOCUMENT_EXTENSIONS.contains(&extension.as_str())
        || TEXT_EXTENSIONS.contains(&extension.as_str())
}

/// Extract and chunk a supported text or document file.
pub fn extract_file(path: &Path) -> Result<ExtractedFile> {
    let extension = extension_lower(path)
        .ok_or_else(|| Error::Memory(format!("文件没有受支持的扩展名: {}", path.display())))?;
    if DOCUMENT_EXTENSIONS.contains(&extension.as_str()) {
        extract_document(path)
    } else if TEXT_EXTENSIONS.contains(&extension.as_str()) {
        extract_text(path)
    } else {
        Err(Error::Memory(format!(
            "不支持索引的文件类型 .{extension}: {}",
            path.display()
        )))
    }
}

fn extract_text(path: &Path) -> Result<ExtractedFile> {
    let metadata = fs::metadata(path)?;
    if metadata.len() > MAX_TEXT_FILE_BYTES {
        return Err(Error::Memory(format!(
            "{} 超过文本索引大小上限（{} 字节）",
            path.display(),
            MAX_TEXT_FILE_BYTES
        )));
    }
    let bytes = fs::read(path)?;
    let text = String::from_utf8(bytes)
        .map_err(|_| Error::Memory(format!("{} 不是 UTF-8 文本，跳过索引", path.display())))?;
    let mut chunks = chunk_text(&text, CHUNK_CHARS, CHUNK_OVERLAP);
    let truncated = chunks.len() > MAX_CHUNKS_PER_FILE;
    if truncated {
        chunks.truncate(MAX_CHUNKS_PER_FILE);
    }
    Ok(ExtractedFile {
        format: "text".to_string(),
        chunks: chunks
            .into_iter()
            .map(|text| ExtractedDocChunk {
                text,
                unit_key: None,
                unit_label: None,
            })
            .collect(),
        truncated,
    })
}

fn extract_document(path: &Path) -> Result<ExtractedFile> {
    let info = minagent_docs::inspect(path)
        .map_err(|error| Error::Memory(format!("解析 {} 失败: {error}", path.display())))?;
    let mut chunks = Vec::new();
    let mut truncated = false;
    match info.unit_kind {
        minagent_docs::UnitKind::Page => {
            for page in 1..=info.unit_count {
                if chunks.len() >= MAX_CHUNKS_PER_FILE {
                    truncated = true;
                    break;
                }
                read_unit(path, Some(&page.to_string()), &mut chunks, &mut truncated)?;
            }
        }
        minagent_docs::UnitKind::Whole => {
            read_unit(path, None, &mut chunks, &mut truncated)?;
        }
        minagent_docs::UnitKind::Slide => {
            for slide in 1..=info.unit_count {
                if chunks.len() >= MAX_CHUNKS_PER_FILE {
                    truncated = true;
                    break;
                }
                read_unit(path, Some(&slide.to_string()), &mut chunks, &mut truncated)?;
            }
        }
        minagent_docs::UnitKind::Sheet => {
            for unit in &info.units {
                if chunks.len() >= MAX_CHUNKS_PER_FILE {
                    truncated = true;
                    break;
                }
                let key = (!unit.key.trim().is_empty()).then_some(unit.key.as_str());
                read_unit(path, key, &mut chunks, &mut truncated)?;
            }
        }
    }
    if !truncated && info.units_truncated {
        truncated = true;
    }
    Ok(ExtractedFile {
        format: info.format.label().to_string(),
        chunks,
        truncated,
    })
}

fn read_unit(
    path: &Path,
    unit: Option<&str>,
    output: &mut Vec<ExtractedDocChunk>,
    truncated: &mut bool,
) -> Result<()> {
    let mut offset = 0usize;
    loop {
        if output.len() >= MAX_CHUNKS_PER_FILE {
            *truncated = true;
            break;
        }
        let window = minagent_docs::read_window(path, unit, offset, READ_WINDOW_CHARS)
            .map_err(|error| Error::Memory(format!("解析 {} 失败: {error}", path.display())))?;
        if !window.text.trim().is_empty() {
            for text in chunk_text(&window.text, CHUNK_CHARS, CHUNK_OVERLAP) {
                output.push(ExtractedDocChunk {
                    text,
                    unit_key: window.unit_key.clone(),
                    unit_label: Some(window.unit_label.clone()),
                });
                if output.len() >= MAX_CHUNKS_PER_FILE {
                    *truncated = true;
                    break;
                }
            }
        }
        if *truncated {
            break;
        }
        match window.next_offset {
            Some(next) if next > offset => offset = next,
            _ => break,
        }
    }
    Ok(())
}

pub fn scan_workspace(workspace: &Path) -> ScanResult {
    let mut result = ScanResult::default();
    if !workspace.is_dir() {
        result
            .errors
            .push(format!("工作区不存在或不是目录: {}", workspace.display()));
        return result;
    }
    visit_dir(workspace, workspace, &mut result);
    result
}

fn visit_dir(root: &Path, dir: &Path, result: &mut ScanResult) {
    if result.files.len() >= MAX_FILES_PER_WORKSPACE {
        result.truncated = true;
        return;
    }
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) => {
            result
                .errors
                .push(format!("无法读取目录 {}: {error}", dir.display()));
            return;
        }
    };
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                result.errors.push(format!("目录项读取失败: {error}"));
                continue;
            }
        };
        let file_type = match entry.file_type() {
            Ok(file_type) => file_type,
            Err(error) => {
                result
                    .errors
                    .push(format!("无法读取类型 {}: {error}", entry.path().display()));
                continue;
            }
        };
        if file_type.is_symlink() {
            continue;
        }
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if file_type.is_dir() {
            if name == ".minagent" {
                let uploads = path.join("uploads");
                if uploads.is_dir() {
                    visit_dir(root, &uploads, result);
                }
                continue;
            }
            if should_skip_dir(&name) {
                continue;
            }
            visit_dir(root, &path, result);
            if result.truncated {
                return;
            }
            continue;
        }
        if !file_type.is_file() || name.starts_with('.') {
            continue;
        }
        if !is_supported_file(&path) {
            continue;
        }
        if result.files.len() >= MAX_FILES_PER_WORKSPACE {
            result.truncated = true;
            return;
        }
        let metadata = match entry.metadata() {
            Ok(metadata) => metadata,
            Err(error) => {
                result
                    .errors
                    .push(format!("无法读取元数据 {}: {error}", path.display()));
                continue;
            }
        };
        let relative_path = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        result.files.push(ScannedFile {
            relative_path,
            absolute_path: path,
            mtime_ms: mtime_ms(&metadata),
            size: metadata.len(),
        });
    }
}

fn should_skip_dir(name: &str) -> bool {
    name.starts_with('.') || SKIPPED_DIRS.contains(&name)
}

fn extension_lower(path: &Path) -> Option<String> {
    path.extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| extension.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::Message;
    use uuid::Uuid;

    #[test]
    fn extracts_only_visible_user_and_assistant_messages() {
        let mut session = Session::new("/tmp/ws");
        session.messages.push(Message::user("hello"));
        session.messages.push(Message::assistant("world", None, Vec::new()));
        session.messages.push(Message::system("system"));
        session.messages.push(Message::tool("call_1", "tool output", false));
        session.messages.push(Message::hidden_user("hidden"));
        let messages = extract_session_messages(&session);
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].role, "user");
        assert_eq!(messages[1].role, "assistant");
    }

    #[test]
    fn scans_workspace_but_skips_internal_and_hidden_dirs() {
        let root = std::env::temp_dir().join(format!("minagent-scan-{}", Uuid::new_v4()));
        fs::create_dir_all(root.join("docs")).unwrap();
        fs::create_dir_all(root.join("node_modules")).unwrap();
        fs::create_dir_all(root.join(".git")).unwrap();
        fs::create_dir_all(root.join(".minagent/uploads")).unwrap();
        fs::write(root.join("docs/note.md"), "hello").unwrap();
        fs::write(root.join("node_modules/skip.md"), "skip").unwrap();
        fs::write(root.join(".git/skip.md"), "skip").unwrap();
        fs::write(root.join(".minagent/uploads/paper.md"), "upload").unwrap();
        fs::write(root.join(".hidden.md"), "hidden").unwrap();
        let result = scan_workspace(&root);
        let paths: Vec<&str> = result
            .files
            .iter()
            .map(|file| file.relative_path.as_str())
            .collect();
        assert!(paths.contains(&"docs/note.md"));
        assert!(paths.contains(&".minagent/uploads/paper.md"));
        assert!(!paths.iter().any(|path| path.contains("node_modules")));
        assert!(!paths.iter().any(|path| path.contains(".git")));
        assert!(!paths.iter().any(|path| path.contains(".hidden")));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn extracts_pdf_fixture_with_page_metadata() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../docs/tests/fixtures/pdf/simple_text.pdf");
        let extracted = extract_file(&path).unwrap();
        assert!(!extracted.chunks.is_empty());
        assert_eq!(extracted.chunks[0].unit_key.as_deref(), Some("1"));
        assert!(extracted.chunks[0]
            .unit_label
            .as_deref()
            .unwrap_or_default()
            .contains("1"));
    }
}
