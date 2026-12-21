//! Document format detection and unit kinds.

use std::path::Path;

use crate::DocumentError;

/// A document format handled by the reader.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocumentFormat {
    Pdf,
    Docx,
    Doc,
    Xlsx,
    Xls,
    Pptx,
    Ppt,
}

/// How a document is divided into readable units.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnitKind {
    /// PDF pages.
    Page,
    /// PowerPoint slides.
    Slide,
    /// Excel worksheets.
    Sheet,
    /// The whole Word document.
    Whole,
}

impl DocumentFormat {
    /// Detect the format from the file extension. Content validation happens
    /// later, in the format-specific parser.
    pub fn from_path(path: &Path) -> Result<Self, DocumentError> {
        let extension = path
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        match extension.as_str() {
            "pdf" => Ok(Self::Pdf),
            "docx" => Ok(Self::Docx),
            "doc" => Ok(Self::Doc),
            "xlsx" => Ok(Self::Xlsx),
            "xls" => Ok(Self::Xls),
            "pptx" => Ok(Self::Pptx),
            "ppt" => Ok(Self::Ppt),
            "" => Err(DocumentError::UnsupportedFormat(
                "文件没有扩展名。支持 .pdf、.docx、.doc、.xlsx、.xls、.pptx、.ppt".to_string(),
            )),
            other => Err(DocumentError::UnsupportedFormat(format!(
                ".{other} 暂不支持。支持 .pdf、.docx、.doc、.xlsx、.xls、.pptx、.ppt；宏启用格式、模板、ODF、RTF、WPS 等请先另存为受支持格式"
            ))),
        }
    }

    /// Human-readable name used in tool results.
    pub fn label(self) -> &'static str {
        match self {
            Self::Pdf => "PDF",
            Self::Docx => "Word (DOCX)",
            Self::Doc => "Word (DOC)",
            Self::Xlsx => "Excel (XLSX)",
            Self::Xls => "Excel (XLS)",
            Self::Pptx => "PowerPoint (PPTX)",
            Self::Ppt => "PowerPoint (PPT)",
        }
    }

    /// The unit kind exposed by this format.
    pub fn unit_kind(self) -> UnitKind {
        match self {
            Self::Pdf => UnitKind::Page,
            Self::Docx | Self::Doc => UnitKind::Whole,
            Self::Xlsx | Self::Xls => UnitKind::Sheet,
            Self::Pptx | Self::Ppt => UnitKind::Slide,
        }
    }

    /// The format type reported by `undoc` for this extension.
    pub(crate) fn expected_undoc_format(self) -> undoc::FormatType {
        match self {
            Self::Pdf => unreachable!("PDF is not an Office format"),
            Self::Docx => undoc::FormatType::Docx,
            Self::Doc => undoc::FormatType::Doc,
            Self::Xlsx => undoc::FormatType::Xlsx,
            Self::Xls => undoc::FormatType::Xls,
            Self::Pptx => undoc::FormatType::Pptx,
            Self::Ppt => undoc::FormatType::Ppt,
        }
    }

    pub(crate) fn is_pdf(self) -> bool {
        matches!(self, Self::Pdf)
    }
}

/// Validate common file constraints and return the format and size.
pub(crate) fn validate_common(path: &Path) -> Result<(DocumentFormat, u64), DocumentError> {
    let format = DocumentFormat::from_path(path)?;
    let metadata = std::fs::metadata(path)
        .map_err(|error| DocumentError::Io(format!("无法访问 {}: {error}", path.display())))?;
    if !metadata.is_file() {
        return Err(DocumentError::Io(format!(
            "不是普通文件: {}",
            path.display()
        )));
    }
    let size = metadata.len();
    if size > crate::MAX_DOCUMENT_BYTES {
        return Err(DocumentError::TooLarge(format!(
            "文件 {} 字节，上限 {} 字节",
            size,
            crate::MAX_DOCUMENT_BYTES
        )));
    }
    Ok((format, size))
}
