use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use minagent_docs::{
    inspect, read_window, search, DocumentError, DocumentFormat, UnitKind, MAX_DOCUMENT_BYTES,
};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

fn fixture(relative: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(relative)
}

fn temp_file(name: &str, contents: &[u8]) -> (tempfile::TempDir, PathBuf) {
    let directory = tempfile::tempdir().expect("create temp dir");
    let path = directory.path().join(name);
    fs::write(&path, contents).expect("write temp file");
    (directory, path)
}

fn copy_to_temp(relative: &str, name: &str) -> (tempfile::TempDir, PathBuf) {
    let directory = tempfile::tempdir().expect("create temp dir");
    let path = directory.path().join(name);
    fs::copy(fixture(relative), &path).expect("copy fixture");
    (directory, path)
}

#[test]
fn pdf_inspect_read_and_window() {
    let path = fixture("pdf/simple_text.pdf");
    let info = inspect(&path).expect("inspect pdf");
    assert_eq!(info.format, DocumentFormat::Pdf);
    assert_eq!(info.unit_kind, UnitKind::Page);
    assert_eq!(info.unit_count, 1);
    assert!(info.total_chars.is_none());
    assert!(info.units.is_empty());

    let window = read_window(&path, None, 0, 200).expect("read pdf");
    assert_eq!(window.unit_key.as_deref(), Some("1"));
    assert_eq!(window.unit_label, "第 1 页");
    assert!(window.text.contains("Hello world"));
    assert!(window.text.contains("Right block"));
    assert_eq!(window.next_offset, None);
    assert!(window.warnings.is_empty());

    let first = read_window(&path, Some("1"), 0, 5).expect("read prefix");
    assert_eq!(first.text, "Hello");
    assert_eq!(first.next_offset, Some(5));
    let second = read_window(&path, Some("1"), 5, 5).expect("read next window");
    assert_eq!(second.text, " worl");
    assert_eq!(second.next_offset, Some(10));
}

#[test]
fn pdf_multiple_pages_and_search() {
    let path = fixture("pdf/multipage.pdf");
    let info = inspect(&path).expect("inspect multipage pdf");
    assert_eq!(info.unit_count, 2);

    let page_two = read_window(&path, Some("2"), 0, 200).expect("read page two");
    assert!(page_two.text.contains("Page Two"));
    assert!(!page_two.text.contains("Page One"));

    let outcome = search(&path, "PAGE", None, 10).expect("search pdf");
    assert_eq!(outcome.total_matches, 2);
    assert_eq!(outcome.matches.len(), 2);
    assert_eq!(outcome.matches[0].unit_key, "1");
    assert_eq!(outcome.matches[1].unit_key, "2");

    let limited = search(&path, "page", None, 1).expect("limited search");
    assert_eq!(limited.matches.len(), 1);
    assert_eq!(limited.total_matches, 2);

    assert!(matches!(
        read_window(&path, Some("99"), 0, 100),
        Err(DocumentError::UnitNotFound(_))
    ));
    assert!(matches!(
        search(&path, "page", Some("nope"), 5),
        Err(DocumentError::UnitNotFound(_))
    ));
}

#[test]
fn pdf_without_text_reports_warning() {
    let path = fixture("pdf/empty_page.pdf");
    let info = inspect(&path).expect("inspect empty pdf");
    assert_eq!(info.unit_count, 1);
    let window = read_window(&path, None, 0, 100).expect("read empty page");
    assert!(window.text.is_empty());
    assert!(window
        .warnings
        .iter()
        .any(|warning| warning.contains("OCR")));
}

#[test]
fn pdf_extracts_chinese_text() {
    let path = fixture("pdf/chinese.pdf");
    let window = read_window(&path, None, 0, 100).expect("read chinese pdf");
    assert!(window.text.contains("中文测试"), "got: {}", window.text);
    let outcome = search(&path, "测试", None, 5).expect("search chinese pdf");
    assert_eq!(outcome.total_matches, 1);
}

#[test]
fn pdf_table_text_is_readable() {
    let path = fixture("pdf/table_lines.pdf");
    let window = read_window(&path, None, 0, 2_000).expect("read table pdf");
    for expected in ["Name", "Age", "City", "Alice", "Oakland", "Cara", "San Jose"] {
        assert!(window.text.contains(expected), "missing {expected}");
    }
}

#[test]
fn docx_inspect_read_and_search() {
    let path = fixture("office/docx-fixture.docx");
    let info = inspect(&path).expect("inspect docx");
    assert_eq!(info.format, DocumentFormat::Docx);
    assert_eq!(info.unit_kind, UnitKind::Whole);
    assert_eq!(info.title, "Document Reading Fixture");
    assert_eq!(info.unit_count, 1);
    assert!(info.total_chars.unwrap_or(0) > 100);

    let window = read_window(&path, None, 0, 10_000).expect("read docx");
    assert!(window.unit_key.is_none());
    assert!(window.unit_label == "全文");
    assert!(window.text.contains("# 实验方法"));
    assert!(window.text.contains("本文件用于测试"));
    assert!(window.text.contains("| 方法 | 准确率 |"));
    assert!(window.text.contains("| 本文方法 | 95.0% |"));
    assert!(window.next_offset.is_none());

    let first = read_window(&path, None, 0, 10).expect("read docx prefix");
    assert_eq!(first.text.chars().count(), 10);
    assert_eq!(first.next_offset, Some(10));
    let second = read_window(&path, None, 10, 20).expect("read docx middle");
    assert_eq!(second.text.chars().count(), 20);
    assert_eq!(second.next_offset, Some(30));

    let outcome = search(&path, "实验方法", None, 5).expect("search docx");
    assert_eq!(outcome.total_matches, 1);
    assert_eq!(outcome.matches[0].unit_label, "全文");
    assert!(outcome.matches[0].snippet.contains("实验方法"));

    assert!(matches!(
        read_window(&path, Some("doc"), 0, 100),
        Err(DocumentError::UnitNotFound(_))
    ));
}

#[test]
fn xlsx_inspect_read_sheets_and_search() {
    let path = fixture("office/xlsx-fixture.xlsx");
    let info = inspect(&path).expect("inspect xlsx");
    assert_eq!(info.format, DocumentFormat::Xlsx);
    assert_eq!(info.unit_kind, UnitKind::Sheet);
    assert_eq!(info.unit_count, 2);
    let keys: Vec<&str> = info.units.iter().map(|unit| unit.key.as_str()).collect();
    assert_eq!(keys, ["Summary", "数据"]);

    let default_sheet = read_window(&path, None, 0, 10_000).expect("read first sheet");
    assert_eq!(default_sheet.unit_key.as_deref(), Some("Summary"));
    assert!(default_sheet.text.contains("## Summary"));
    assert!(default_sheet.text.contains("Our method"));
    assert!(default_sheet.text.contains("0.95"));

    let chinese_sheet = read_window(&path, Some("数据"), 0, 10_000).expect("read sheet 数据");
    assert_eq!(chinese_sheet.unit_key.as_deref(), Some("数据"));
    assert!(chinese_sheet.text.contains("中文单元格"));
    assert!(chinese_sheet.text.contains("42"));

    let outcome = search(&path, "METHOD", None, 10).expect("search xlsx");
    assert_eq!(outcome.total_matches, 2);
    assert!(outcome
        .matches
        .iter()
        .all(|item| item.unit_key == "Summary"));

    let error = read_window(&path, Some("不存在"), 0, 100).expect_err("missing sheet");
    let message = error.to_string();
    assert!(matches!(error, DocumentError::UnitNotFound(_)));
    assert!(message.contains("Summary"));
    assert!(message.contains("数据"));
}

#[test]
fn pptx_inspect_read_slides_and_search() {
    let path = fixture("office/pptx-fixture.pptx");
    let info = inspect(&path).expect("inspect pptx");
    assert_eq!(info.format, DocumentFormat::Pptx);
    assert_eq!(info.unit_kind, UnitKind::Slide);
    assert_eq!(info.unit_count, 2);
    assert!(info.units[0].label.contains("Slide 1"));

    let first = read_window(&path, None, 0, 10_000).expect("read first slide");
    assert_eq!(first.unit_key.as_deref(), Some("1"));
    assert!(first.text.contains("Slide One"));
    assert!(first.text.contains("First bullet"));

    let second = read_window(&path, Some("2"), 0, 10_000).expect("read second slide");
    assert_eq!(second.unit_key.as_deref(), Some("2"));
    assert!(second.text.contains("中文内容分析"));

    let outcome = search(&path, "内容", None, 5).expect("search pptx");
    assert_eq!(outcome.total_matches, 1);
    assert_eq!(outcome.matches[0].unit_key, "2");

    assert!(matches!(
        read_window(&path, Some("3"), 0, 100),
        Err(DocumentError::UnitNotFound(_))
    ));
    assert!(matches!(
        read_window(&path, Some("one"), 0, 100),
        Err(DocumentError::UnitNotFound(_))
    ));
}

#[test]
fn legacy_office_formats_are_readable() {
    let doc = fixture("legacy/word97.doc");
    let doc_info = inspect(&doc).expect("inspect legacy doc");
    assert_eq!(doc_info.format, DocumentFormat::Doc);
    assert_eq!(doc_info.unit_kind, UnitKind::Whole);
    let doc_window = read_window(&doc, None, 0, 10_000).expect("read legacy doc");
    assert!(doc_window.text.contains("정비"));

    let xls = fixture("legacy/excel97.xls");
    let xls_info = inspect(&xls).expect("inspect legacy xls");
    assert_eq!(xls_info.format, DocumentFormat::Xls);
    assert_eq!(xls_info.unit_kind, UnitKind::Sheet);
    assert_eq!(xls_info.unit_count, 3);
    let xls_window = read_window(&xls, None, 0, 10_000).expect("read legacy xls");
    assert!(xls_window.text.contains("Test spreadsheet"));

    let ppt = fixture("legacy/powerpoint97.ppt");
    let ppt_info = inspect(&ppt).expect("inspect legacy ppt");
    assert_eq!(ppt_info.format, DocumentFormat::Ppt);
    assert_eq!(ppt_info.unit_kind, UnitKind::Slide);
    assert_eq!(ppt_info.unit_count, 2);
    let ppt_window = read_window(&ppt, None, 0, 10_000).expect("read legacy ppt");
    assert!(ppt_window.text.contains("Title of the first slide"));
    assert!(ppt_window.text.contains("Notes"));
}

#[test]
fn rejects_unsupported_and_mismatched_files() {
    let directory = tempfile::tempdir().expect("create temp dir");
    let odt = directory.path().join("notes.odt");
    fs::write(&odt, b"not an odf file").expect("write odt");
    assert!(matches!(
        inspect(&odt),
        Err(DocumentError::UnsupportedFormat(_))
    ));

    let (_dir, fake_docx) = copy_to_temp("pdf/simple_text.pdf", "fake.docx");
    assert!(inspect(&fake_docx).is_err());

    let (_dir, corrupt_pdf) = temp_file("corrupt.pdf", b"%PDF-1.4\nnot actually a pdf");
    assert!(inspect(&corrupt_pdf).is_err());

    let (_dir, corrupt_zip) = temp_file("corrupt.docx", b"PK\x03\x04garbage");
    assert!(inspect(&corrupt_zip).is_err());

    assert!(matches!(
        inspect(Path::new("/definitely/not/here.pdf")),
        Err(DocumentError::Io(_))
    ));
}

#[test]
fn rejects_oversized_and_compressed_bomb_files() {
    let directory = tempfile::tempdir().expect("create temp dir");
    let oversized = directory.path().join("huge.pdf");
    let file = File::create(&oversized).expect("create sparse file");
    file.set_len(MAX_DOCUMENT_BYTES + 1)
        .expect("extend sparse file");
    assert!(matches!(
        inspect(&oversized),
        Err(DocumentError::TooLarge(_))
    ));

    let bomb = directory.path().join("bomb.docx");
    let file = File::create(&bomb).expect("create zip");
    let mut writer = ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    writer
        .start_file("word/document.xml", options)
        .expect("start zip entry");
    writer
        .write_all(&vec![b'A'; 5 * 1024 * 1024])
        .expect("write zip entry");
    writer.finish().expect("finish zip");
    assert!(matches!(inspect(&bomb), Err(DocumentError::TooComplex(_))));
}

#[test]
fn validates_arguments() {
    let path = fixture("pdf/simple_text.pdf");
    assert!(matches!(
        read_window(&path, None, 0, 0),
        Err(DocumentError::InvalidArgument(_))
    ));
    assert!(matches!(
        search(&path, "   ", None, 5),
        Err(DocumentError::InvalidArgument(_))
    ));
    assert!(matches!(
        search(&path, "hello", None, 0),
        Err(DocumentError::InvalidArgument(_))
    ));
}

#[test]
fn encrypted_office_document_reports_encrypted() {
    let path = fixture("legacy/encrypted.ppt");
    let error = inspect(&path).expect_err("encrypted document must not be readable");
    assert!(matches!(error, DocumentError::Encrypted), "got: {error}");
}
