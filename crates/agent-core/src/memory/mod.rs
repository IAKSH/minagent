//! Local memory and RAG support.
//!
//! The module stores chat messages globally and workspace documents per
//! workspace, using cloud embeddings and a small local file index. It is
//! intentionally independent from Tauri and from any RAG framework.

pub mod chunk;
pub mod config;
pub mod embed;
pub mod ingest;
pub mod limits;
pub mod recall;
pub mod runtime;
pub mod store;
pub mod tools;

pub use config::{
    EmbeddingSpec, MemoryConfig, MemoryEmbeddingConfig, MemoryRecallConfig, MemoryWorkspaceConfig,
};
pub use recall::{
    format_hit, format_hits, format_recall_block, MemoryHit, MemoryRecall, MemorySource,
    RecallOutcome, RecallRequest,
};
pub use runtime::{
    MemoryJobStatus, MemoryRuntime, MemoryStatus, SessionIndexStats, WorkspaceIndexStats,
    WorkspaceStatus,
};
pub use tools::{memory_tools, KNOWLEDGE_SEARCH_TOOL, MEMORY_SEARCH_TOOL};
