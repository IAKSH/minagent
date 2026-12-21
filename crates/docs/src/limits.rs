//! Hard limits for document extraction.
//!
//! These values are part of the product behaviour: the tools document them and
//! tests assert them. Keep the tool descriptions and README in sync.

/// Maximum document size accepted by the reader.
pub const MAX_DOCUMENT_BYTES: u64 = 32 * 1024 * 1024;
/// Maximum number of pages accepted for PDF documents.
pub const MAX_PDF_PAGES: usize = 2_000;
/// Maximum number of units (slides or worksheets) in an Office document.
pub const MAX_UNITS: usize = 2_000;
/// Maximum number of characters extracted from one document.
pub const MAX_EXTRACTED_CHARS: usize = 4_000_000;
/// Maximum number of units listed by [`crate::inspect`].
pub const MAX_LISTED_UNITS: usize = 100;

/// Maximum number of entries in an Office ZIP package.
pub const MAX_ZIP_ENTRIES: usize = 4_096;
/// Maximum total uncompressed size of an Office ZIP package.
pub const MAX_ZIP_UNCOMPRESSED_BYTES: u64 = 128 * 1024 * 1024;
/// Maximum uncompressed size of a single Office ZIP entry.
pub const MAX_ZIP_ENTRY_BYTES: u64 = 64 * 1024 * 1024;
/// Maximum compression ratio accepted for larger Office ZIP entries.
pub const MAX_ZIP_COMPRESSION_RATIO: u64 = 200;
/// Only check the compression ratio for entries larger than this.
pub const MIN_RATIO_CHECK_BYTES: u64 = 1024 * 1024;
