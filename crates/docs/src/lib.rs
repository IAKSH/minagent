//! Pure-Rust document text extraction for the built-in document tools.
//!
//! The crate only deals with files and produces plain text windows. It does
//! not know about agents, Tauri, workspaces, or tool output budgets.

mod format;
mod limits;
mod office;
mod pdf;
mod text;

pub use format::{DocumentFormat, UnitKind};
pub use limits::*;

use std::path::Path;

use thiserror::Error;

/// Errors returned by document inspection and extraction.
#[derive(Debug, Error)]
pub enum DocumentError {
    #[error("不支持的文档格式：{0}")]
    UnsupportedFormat(String),
    #[error("文档格式与扩展名不匹配：{0}")]
    FormatMismatch(String),
    #[error("无法读取文件：{0}")]
    Io(String),
    #[error("文档过大：{0}")]
    TooLarge(String),
    #[error("文档已加密或受密码保护，无法读取")]
    Encrypted,
    #[error("文档解析失败：{0}")]
    Parse(String),
    #[error("文档结构过于复杂：{0}")]
    TooComplex(String),
    #[error("找不到指定的单元：{0}")]
    UnitNotFound(String),
    #[error("参数错误：{0}")]
    InvalidArgument(String),
}

/// One readable unit of a document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitInfo {
    /// Value accepted by the `unit` argument of [`read_window`] and [`search`].
    pub key: String,
    /// Human-readable label.
    pub label: String,
    /// Number of characters in the extracted unit.
    pub chars: usize,
}

/// Document metadata and structure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentInfo {
    pub format: DocumentFormat,
    pub title: String,
    pub unit_kind: UnitKind,
    /// Total number of units (pages, slides, worksheets, or 1 for Word).
    pub unit_count: usize,
    /// At most [`MAX_LISTED_UNITS`] units. PDFs leave this empty and expose
    /// their page count through `unit_count`.
    pub units: Vec<UnitInfo>,
    pub units_truncated: bool,
    /// Total extracted character count when it is known without reading a page
    /// on demand. `None` for PDFs.
    pub total_chars: Option<usize>,
    pub warnings: Vec<String>,
}

/// A character window inside one unit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentWindow {
    /// Value to pass as `unit` for the next read, or `None` for Word.
    pub unit_key: Option<String>,
    pub unit_label: String,
    pub unit_chars: usize,
    pub offset: usize,
    pub text: String,
    /// Offset of the next window, if any content remains.
    pub next_offset: Option<usize>,
    pub warnings: Vec<String>,
}

/// One text match inside a document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchMatch {
    /// Empty for Word documents, which have no unit.
    pub unit_key: String,
    pub unit_label: String,
    /// Character offset from the start of the unit.
    pub offset: usize,
    pub snippet: String,
}

/// Search results and the total number of matches.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchOutcome {
    pub matches: Vec<SearchMatch>,
    pub total_matches: usize,
}

/// Inspect a document without extracting the body of a PDF.
pub fn inspect(path: &Path) -> Result<DocumentInfo, DocumentError> {
    let (format, _) = format::validate_common(path)?;
    if format.is_pdf() {
        pdf::inspect(path)
    } else {
        office::inspect(path, format)
    }
}

/// Read a character window from one unit.
pub fn read_window(
    path: &Path,
    unit: Option<&str>,
    offset: usize,
    max_chars: usize,
) -> Result<DocumentWindow, DocumentError> {
    if max_chars == 0 {
        return Err(DocumentError::InvalidArgument(
            "max_chars 必须大于 0".to_string(),
        ));
    }
    let (format, _) = format::validate_common(path)?;
    if format.is_pdf() {
        pdf::read_window(path, unit, offset, max_chars)
    } else {
        office::read_window(path, format, unit, offset, max_chars)
    }
}

/// Search inside a document. Matching is case-insensitive.
pub fn search(
    path: &Path,
    query: &str,
    unit: Option<&str>,
    max_matches: usize,
) -> Result<SearchOutcome, DocumentError> {
    if max_matches == 0 {
        return Err(DocumentError::InvalidArgument(
            "max_matches 必须大于 0".to_string(),
        ));
    }
    if query.trim().is_empty() {
        return Err(DocumentError::InvalidArgument(
            "查询内容不能为空".to_string(),
        ));
    }
    let (format, _) = format::validate_common(path)?;
    if format.is_pdf() {
        pdf::search(path, query, unit, max_matches)
    } else {
        office::search(path, format, query, unit, max_matches)
    }
}

/// Fallback title when a document has no usable metadata title.
pub(crate) fn fallback_title(path: &Path) -> String {
    path.file_name()
        .and_then(|name| name.to_str())
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| "未命名文档".to_string())
}

/// Use a metadata title when it is usable, capped so malformed metadata cannot
/// inflate every tool result.
pub(crate) fn finalize_title(candidate: Option<String>, path: &Path) -> String {
    const MAX_TITLE_CHARS: usize = 200;
    let Some(candidate) = candidate else {
        return fallback_title(path);
    };
    let trimmed = candidate.trim();
    if trimmed.is_empty() {
        return fallback_title(path);
    }
    let total = trimmed.chars().count();
    let mut title: String = trimmed.chars().take(MAX_TITLE_CHARS).collect();
    if total > MAX_TITLE_CHARS {
        title.push('…');
    }
    title
}

/// Keep third-party error messages short enough to live in a tool result.
pub(crate) fn brief(text: &str) -> String {
    const LIMIT: usize = 240;
    let mut output: String = text.chars().take(LIMIT).collect();
    if text.chars().count() > LIMIT {
        output.push('…');
    }
    output
}

/// Build a character-based window. `offset` is clamped to the unit length.
pub(crate) fn slice_text(
    text: &str,
    unit_key: Option<String>,
    unit_label: String,
    offset: usize,
    max_chars: usize,
    empty_warning: &str,
) -> DocumentWindow {
    let total = text.chars().count();
    let start = offset.min(total);
    let text_window: String = text.chars().skip(start).take(max_chars).collect();
    let end = start + text_window.chars().count();
    let next_offset = if end < total { Some(end) } else { None };
    let mut warnings = Vec::new();
    if total == 0 {
        warnings.push(empty_warning.to_string());
    } else if offset > total {
        warnings.push(format!("offset={offset} 超出单元长度（共 {total} 字符）"));
    }
    DocumentWindow {
        unit_key,
        unit_label,
        unit_chars: total,
        offset,
        text: text_window,
        next_offset,
        warnings,
    }
}
