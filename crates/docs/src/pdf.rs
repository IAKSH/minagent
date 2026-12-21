//! PDF extraction backed by `pdfsink-rs`.

use std::path::Path;

use pdfsink_rs::PdfDocument;

use crate::text::{clean_text, compile_query, find_hits};
use crate::{
    slice_text, DocumentError, DocumentFormat, DocumentInfo, DocumentWindow, SearchMatch,
    SearchOutcome, UnitKind, MAX_EXTRACTED_CHARS, MAX_PDF_PAGES,
};

pub(crate) fn inspect(path: &Path) -> Result<DocumentInfo, DocumentError> {
    let document = PdfDocument::open(path).map_err(|error| map_pdf_error(error, path))?;
    let pages = document.len();
    if pages > MAX_PDF_PAGES {
        return Err(DocumentError::TooComplex(format!(
            "PDF 共 {pages} 页，超过上限 {MAX_PDF_PAGES} 页"
        )));
    }
    let mut warnings = Vec::new();
    if pages == 0 {
        warnings.push("文档没有页面".to_string());
    }
    Ok(DocumentInfo {
        format: DocumentFormat::Pdf,
        title: crate::finalize_title(document_title(&document), path),
        unit_kind: UnitKind::Page,
        unit_count: pages,
        units: Vec::new(),
        units_truncated: false,
        total_chars: None,
        warnings,
    })
}

pub(crate) fn read_window(
    path: &Path,
    unit: Option<&str>,
    offset: usize,
    max_chars: usize,
) -> Result<DocumentWindow, DocumentError> {
    let page = requested_page(unit)?;
    let text = extract_page(path, page)?;
    if text.chars().count() > MAX_EXTRACTED_CHARS {
        return Err(DocumentError::TooComplex(format!(
            "第 {page} 页文本超过上限 {MAX_EXTRACTED_CHARS} 字符"
        )));
    }
    Ok(slice_text(
        &text,
        Some(page.to_string()),
        format!("第 {page} 页"),
        offset,
        max_chars,
        "该页没有可提取的文本（可能是扫描件或图片；本工具不做 OCR）",
    ))
}

pub(crate) fn search(
    path: &Path,
    query: &str,
    unit: Option<&str>,
    max_matches: usize,
) -> Result<SearchOutcome, DocumentError> {
    let regex = compile_query(query)?;
    let mut matches = Vec::new();
    let mut total_matches = 0usize;

    if let Some(unit) = unit {
        let page = requested_page(Some(unit))?;
        let text = extract_page(path, page)?;
        if text.chars().count() > MAX_EXTRACTED_CHARS {
            return Err(DocumentError::TooComplex(format!(
                "第 {page} 页文本超过上限 {MAX_EXTRACTED_CHARS} 字符"
            )));
        }
        let (hits, found) = find_hits(&text, &regex, max_matches);
        total_matches = total_matches.saturating_add(found);
        for hit in hits {
            matches.push(SearchMatch {
                unit_key: page.to_string(),
                unit_label: format!("第 {page} 页"),
                offset: hit.offset,
                snippet: hit.snippet,
            });
        }
        return Ok(SearchOutcome {
            matches,
            total_matches,
        });
    }

    let document = PdfDocument::open(path).map_err(|error| map_pdf_error(error, path))?;
    let pages = document.len();
    if pages > MAX_PDF_PAGES {
        return Err(DocumentError::TooComplex(format!(
            "PDF 共 {pages} 页，超过上限 {MAX_PDF_PAGES} 页"
        )));
    }
    let mut total_chars = 0usize;
    for page in document.pages() {
        let text = clean_text(&page.extract_text());
        total_chars = total_chars.saturating_add(text.chars().count());
        if total_chars > MAX_EXTRACTED_CHARS {
            return Err(DocumentError::TooComplex(format!(
                "PDF 文本超过上限 {MAX_EXTRACTED_CHARS} 字符"
            )));
        }
        let remaining = max_matches.saturating_sub(matches.len());
        let (hits, found) = find_hits(&text, &regex, remaining);
        total_matches = total_matches.saturating_add(found);
        for hit in hits {
            matches.push(SearchMatch {
                unit_key: page.page_number.to_string(),
                unit_label: format!("第 {} 页", page.page_number),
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

fn document_title(document: &PdfDocument) -> Option<String> {
    for key in ["Title", "title"] {
        if let Some(title) = document.metadata.get(key).and_then(|value| value.as_str()) {
            let title = title.trim();
            if !title.is_empty() {
                return Some(title.to_string());
            }
        }
    }
    None
}

fn requested_page(unit: Option<&str>) -> Result<usize, DocumentError> {
    let raw = unit
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("1");
    let page: usize = raw.parse().map_err(|_| {
        DocumentError::UnitNotFound(format!("PDF 的 unit 必须是页码（1 起），收到 {raw:?}"))
    })?;
    if page == 0 {
        return Err(DocumentError::UnitNotFound("页码从 1 开始".to_string()));
    }
    Ok(page)
}

fn extract_page(path: &Path, page: usize) -> Result<String, DocumentError> {
    let document =
        PdfDocument::open_pages(path, &[page]).map_err(|error| map_pdf_error(error, path))?;
    let page_ref = document
        .pages()
        .iter()
        .find(|item| item.page_number == page)
        .ok_or_else(|| {
            DocumentError::UnitNotFound(format!("页码 {page} 不存在或超出范围（从 1 开始）"))
        })?;
    Ok(clean_text(&page_ref.extract_text()))
}

fn map_pdf_error(error: pdfsink_rs::Error, path: &Path) -> DocumentError {
    if let pdfsink_rs::Error::InvalidPage { page_number } = &error {
        return DocumentError::UnitNotFound(format!(
            "页码 {page_number} 不存在或超出范围（从 1 开始）"
        ));
    }
    let detail = error.to_string();
    let lower = detail.to_ascii_lowercase();
    if lower.contains("encrypt") || lower.contains("password") || lower.contains("decrypt") {
        return DocumentError::Encrypted;
    }
    match error {
        pdfsink_rs::Error::Io(io) => DocumentError::Io(format!("{}: {io}", path.display())),
        _ => DocumentError::Parse(format!("{}: {}", path.display(), crate::brief(&detail))),
    }
}
