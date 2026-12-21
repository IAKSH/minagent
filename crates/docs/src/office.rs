//! Office document extraction backed by `undoc`.

use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::Path;

use undoc::render::{
    render_section_to_string, to_markdown, RenderOptions, SectionMarkerStyle, TableFallback,
};
use undoc::{parse_file, Document};

use crate::text::{clean_text, compile_query, find_hits};
use crate::{
    slice_text, DocumentError, DocumentFormat, DocumentInfo, DocumentWindow, SearchMatch,
    SearchOutcome, UnitInfo, UnitKind, MAX_EXTRACTED_CHARS, MAX_LISTED_UNITS, MAX_UNITS,
    MAX_ZIP_COMPRESSION_RATIO, MAX_ZIP_ENTRIES, MAX_ZIP_ENTRY_BYTES, MAX_ZIP_UNCOMPRESSED_BYTES,
    MIN_RATIO_CHECK_BYTES,
};

pub(crate) fn inspect(path: &Path, format: DocumentFormat) -> Result<DocumentInfo, DocumentError> {
    let document = load_document(path, format)?;
    let count = unit_count(&document, format);
    ensure_unit_count(format, count)?;

    let mut units = Vec::with_capacity(count.min(MAX_LISTED_UNITS));
    let mut total_chars = 0usize;
    for index in 0..count {
        let (key, label) = unit_meta(&document, format, index);
        let text = render_unit(&document, format, index, path)?;
        let chars = text.chars().count();
        total_chars = total_chars.saturating_add(chars);
        if total_chars > MAX_EXTRACTED_CHARS {
            return Err(DocumentError::TooComplex(format!(
                "文档提取文本超过上限 {MAX_EXTRACTED_CHARS} 字符"
            )));
        }
        if index < MAX_LISTED_UNITS {
            units.push(UnitInfo {
                key: key.unwrap_or_default(),
                label,
                chars,
            });
        }
    }

    let mut warnings = Vec::new();
    if total_chars == 0 {
        warnings.push("文档没有可提取的文本（可能是图片或扫描内容；本工具不做 OCR）".to_string());
    }
    if count == 0 {
        warnings.push(match format.unit_kind() {
            UnitKind::Slide => "文档没有幻灯片".to_string(),
            UnitKind::Sheet => "文档没有工作表".to_string(),
            _ => "文档没有可读取的内容".to_string(),
        });
    }

    Ok(DocumentInfo {
        format,
        title: crate::finalize_title(metadata_title(&document), path),
        unit_kind: format.unit_kind(),
        unit_count: count,
        units,
        units_truncated: count > MAX_LISTED_UNITS,
        total_chars: Some(total_chars),
        warnings,
    })
}

pub(crate) fn read_window(
    path: &Path,
    format: DocumentFormat,
    unit: Option<&str>,
    offset: usize,
    max_chars: usize,
) -> Result<DocumentWindow, DocumentError> {
    let document = load_document(path, format)?;
    let count = unit_count(&document, format);
    ensure_unit_count(format, count)?;
    let index = select_unit_index(&document, format, unit)?;
    let (key, label) = unit_meta(&document, format, index);
    let text = render_unit(&document, format, index, path)?;
    if text.chars().count() > MAX_EXTRACTED_CHARS {
        return Err(DocumentError::TooComplex(format!(
            "单元文本超过上限 {MAX_EXTRACTED_CHARS} 字符"
        )));
    }
    Ok(slice_text(
        &text,
        key,
        label,
        offset,
        max_chars,
        "该单元没有可提取的文本（可能是图片或扫描内容；本工具不做 OCR）",
    ))
}

pub(crate) fn search(
    path: &Path,
    format: DocumentFormat,
    query: &str,
    unit: Option<&str>,
    max_matches: usize,
) -> Result<SearchOutcome, DocumentError> {
    let regex = compile_query(query)?;
    let document = load_document(path, format)?;
    let count = unit_count(&document, format);
    ensure_unit_count(format, count)?;

    let indices: Vec<usize> = match format.unit_kind() {
        UnitKind::Whole => {
            if unit.is_some() {
                return Err(DocumentError::UnitNotFound(
                    "Word 文档没有 unit，请省略该参数".to_string(),
                ));
            }
            vec![0]
        }
        _ => match unit.map(str::trim).filter(|value| !value.is_empty()) {
            Some(_) => vec![select_unit_index(&document, format, unit)?],
            None => (0..count).collect(),
        },
    };

    let mut matches = Vec::new();
    let mut total_matches = 0usize;
    let mut total_chars = 0usize;
    for index in indices {
        let (key, label) = unit_meta(&document, format, index);
        let text = render_unit(&document, format, index, path)?;
        total_chars = total_chars.saturating_add(text.chars().count());
        if total_chars > MAX_EXTRACTED_CHARS {
            return Err(DocumentError::TooComplex(format!(
                "文档提取文本超过上限 {MAX_EXTRACTED_CHARS} 字符"
            )));
        }
        let remaining = max_matches.saturating_sub(matches.len());
        let (hits, found) = find_hits(&text, &regex, remaining);
        total_matches = total_matches.saturating_add(found);
        for hit in hits {
            matches.push(SearchMatch {
                unit_key: key.clone().unwrap_or_default(),
                unit_label: label.clone(),
                offset: hit.offset,
                snippet: hit.snippet,
            });
        }
    }

    Ok(SearchOutcome {
        matches,
        total_matches,
    })
}

fn load_document(path: &Path, format: DocumentFormat) -> Result<Document, DocumentError> {
    preflight_zip(path)?;
    let document = parse_file(path).map_err(|error| undoc_error(error, path))?;
    let expected = format.expected_undoc_format();
    if document.format != expected {
        return Err(DocumentError::FormatMismatch(format!(
            "{} 的扩展名表示 {}，但文件内容是 {}",
            path.display(),
            format.label(),
            document.format
        )));
    }
    Ok(document)
}

fn unit_count(document: &Document, format: DocumentFormat) -> usize {
    match format.unit_kind() {
        UnitKind::Whole => 1,
        UnitKind::Slide | UnitKind::Sheet => document.sections.len(),
        UnitKind::Page => unreachable!("PDF is handled by the pdf module"),
    }
}

fn ensure_unit_count(format: DocumentFormat, count: usize) -> Result<(), DocumentError> {
    if matches!(format.unit_kind(), UnitKind::Slide | UnitKind::Sheet) && count > MAX_UNITS {
        return Err(DocumentError::TooComplex(format!(
            "文档包含 {count} 个单元，超过上限 {MAX_UNITS}"
        )));
    }
    Ok(())
}

fn unit_meta(
    document: &Document,
    format: DocumentFormat,
    index: usize,
) -> (Option<String>, String) {
    match format.unit_kind() {
        UnitKind::Whole => (None, "全文".to_string()),
        UnitKind::Slide => {
            let number = index + 1;
            let name = document
                .sections
                .get(index)
                .and_then(|section| section.name.as_deref())
                .map(str::trim)
                .filter(|name| !name.is_empty());
            let label = match name {
                Some(name) => format!("幻灯片 {number}: {name}"),
                None => format!("幻灯片 {number}"),
            };
            (Some(number.to_string()), label)
        }
        UnitKind::Sheet => {
            let name = document
                .sections
                .get(index)
                .and_then(|section| section.name.as_deref())
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| format!("Sheet {}", index + 1));
            (Some(name.clone()), name)
        }
        UnitKind::Page => unreachable!("PDF is handled by the pdf module"),
    }
}

fn select_unit_index(
    document: &Document,
    format: DocumentFormat,
    unit: Option<&str>,
) -> Result<usize, DocumentError> {
    let count = unit_count(document, format);
    match format.unit_kind() {
        UnitKind::Whole => {
            if unit
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .is_some()
            {
                return Err(DocumentError::UnitNotFound(
                    "Word 文档没有 unit，请省略该参数".to_string(),
                ));
            }
            Ok(0)
        }
        UnitKind::Slide => {
            if count == 0 {
                return Err(DocumentError::UnitNotFound("文档没有幻灯片".to_string()));
            }
            let raw = unit
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .unwrap_or("1");
            let number: usize = raw.parse().map_err(|_| {
                DocumentError::UnitNotFound(format!("幻灯片 unit 必须是编号（1 起），收到 {raw:?}"))
            })?;
            if number == 0 || number > count {
                return Err(DocumentError::UnitNotFound(format!(
                    "幻灯片 {number} 不存在；该文档共 {count} 张"
                )));
            }
            Ok(number - 1)
        }
        UnitKind::Sheet => {
            if count == 0 {
                return Err(DocumentError::UnitNotFound("文档没有工作表".to_string()));
            }
            match unit.map(str::trim).filter(|value| !value.is_empty()) {
                None => Ok(0),
                Some(name) => {
                    let names: Vec<String> = (0..count)
                        .map(|index| unit_meta(document, format, index).1)
                        .collect();
                    if let Some(index) = names.iter().position(|item| item == name) {
                        return Ok(index);
                    }
                    let available = names
                        .iter()
                        .take(MAX_LISTED_UNITS)
                        .cloned()
                        .collect::<Vec<_>>()
                        .join("、");
                    Err(DocumentError::UnitNotFound(format!(
                        "工作表 {name:?} 不存在；可选工作表：{available}"
                    )))
                }
            }
        }
        UnitKind::Page => unreachable!("PDF is handled by the pdf module"),
    }
}

fn render_unit(
    document: &Document,
    format: DocumentFormat,
    index: usize,
    path: &Path,
) -> Result<String, DocumentError> {
    let options = render_options();
    let text = match format.unit_kind() {
        UnitKind::Whole => {
            to_markdown(document, &options).map_err(|error| undoc_error(error, path))?
        }
        UnitKind::Slide | UnitKind::Sheet => {
            let section = document.sections.get(index).ok_or_else(|| {
                DocumentError::UnitNotFound(format!("文档没有第 {} 个单元", index + 1))
            })?;
            let resources: HashMap<String, String> = HashMap::new();
            render_section_to_string(section, index, document.format, &options, &resources)
        }
        UnitKind::Page => unreachable!("PDF is handled by the pdf module"),
    };
    Ok(clean_text(&text))
}

fn render_options() -> RenderOptions {
    let mut options = RenderOptions::default();
    options.include_images = false;
    options.table_fallback = TableFallback::Markdown;
    options.cleanup = None;
    options.include_frontmatter = false;
    options.section_markers = SectionMarkerStyle::None;
    options
}

fn metadata_title(document: &Document) -> Option<String> {
    document
        .metadata
        .title
        .as_deref()
        .map(str::trim)
        .filter(|title| !title.is_empty())
        .map(str::to_string)
}

/// Reject Office ZIP packages that would expand far beyond their compressed
/// size before handing them to the parser.
fn preflight_zip(path: &Path) -> Result<(), DocumentError> {
    let mut header = [0u8; 4];
    let mut file = File::open(path)
        .map_err(|error| DocumentError::Io(format!("{}: {error}", path.display())))?;
    let read = file
        .read(&mut header)
        .map_err(|error| DocumentError::Io(format!("{}: {error}", path.display())))?;
    if read < 2 || header[0] != b'P' || header[1] != b'K' {
        // Legacy OLE formats and malformed files are left to the parser.
        return Ok(());
    }

    let file = File::open(path)
        .map_err(|error| DocumentError::Io(format!("{}: {error}", path.display())))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|error| {
        DocumentError::Parse(format!(
            "{}: 压缩包损坏或不是有效的 Office 文档（{}）",
            path.display(),
            crate::brief(&error.to_string())
        ))
    })?;
    if archive.len() > MAX_ZIP_ENTRIES {
        return Err(DocumentError::TooComplex(format!(
            "压缩包包含 {} 个条目，超过上限 {MAX_ZIP_ENTRIES}",
            archive.len()
        )));
    }
    let mut total = 0u64;
    for index in 0..archive.len() {
        let entry = archive.by_index(index).map_err(|error| {
            DocumentError::Parse(format!(
                "{}: 无法读取压缩包条目（{}）",
                path.display(),
                crate::brief(&error.to_string())
            ))
        })?;
        let size = entry.size();
        if size > MAX_ZIP_ENTRY_BYTES {
            return Err(DocumentError::TooComplex(format!(
                "压缩包单个条目解压后 {size} 字节，超过上限 {MAX_ZIP_ENTRY_BYTES} 字节"
            )));
        }
        total = total
            .checked_add(size)
            .ok_or_else(|| DocumentError::TooComplex("压缩包解压总大小溢出".to_string()))?;
        if total > MAX_ZIP_UNCOMPRESSED_BYTES {
            return Err(DocumentError::TooComplex(format!(
                "压缩包解压总大小超过上限 {MAX_ZIP_UNCOMPRESSED_BYTES} 字节"
            )));
        }
        let compressed = entry.compressed_size();
        if size >= MIN_RATIO_CHECK_BYTES
            && compressed > 0
            && size / compressed > MAX_ZIP_COMPRESSION_RATIO
        {
            return Err(DocumentError::TooComplex(format!(
                "压缩包条目 {index} 压缩比过高"
            )));
        }
    }
    Ok(())
}

fn undoc_error(error: undoc::Error, path: &Path) -> DocumentError {
    match error {
        undoc::Error::Io(error) => DocumentError::Io(format!("{}: {error}", path.display())),
        undoc::Error::Encrypted => DocumentError::Encrypted,
        undoc::Error::UnknownFormat => {
            DocumentError::FormatMismatch(format!("{} 不是可识别的 Office 文档", path.display()))
        }
        undoc::Error::UnsupportedFormat(detail) => DocumentError::UnsupportedFormat(format!(
            "{}: {}",
            path.display(),
            crate::brief(&detail)
        )),
        other => DocumentError::Parse(format!(
            "{}: {}",
            path.display(),
            crate::brief(&other.to_string())
        )),
    }
}
