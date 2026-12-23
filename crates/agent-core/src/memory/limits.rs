//! Limits for local indexing. Personal-scale defaults; keep the numbers in one
//! place so scanning and UI status agree.

/// Character window used when splitting chat messages and documents.
pub const CHUNK_CHARS: usize = 1200;
/// Overlap between adjacent chunks to avoid cutting facts in half.
pub const CHUNK_OVERLAP: usize = 150;

/// Maximum size of a plain text/code file that is indexed.
pub const MAX_TEXT_FILE_BYTES: u64 = 2 * 1024 * 1024;
/// Maximum number of workspace files visited in one scan.
pub const MAX_FILES_PER_WORKSPACE: usize = 5000;
/// Maximum number of chunks retained per workspace index.
pub const MAX_CHUNKS_PER_WORKSPACE: usize = 50_000;
/// Maximum number of chunks extracted from one file.
pub const MAX_CHUNKS_PER_FILE: usize = 2_000;
