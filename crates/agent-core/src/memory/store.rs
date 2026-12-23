//! Local JSON index files. Vectors are stored as base64 little-endian f32 so
//! the files stay compact and the app needs no native vector database.

use std::fs;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use chrono::{DateTime, Utc};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::config::EmbeddingSpec;
use crate::error::{Error, Result};

pub const INDEX_VERSION: u32 = 1;
const CHAT_DIR: &str = "chat";
const WORKSPACE_DIR: &str = "workspaces";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StoredChunk {
    pub text: String,
    pub vector: String,
    pub chunk_index: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChatMessageRecord {
    pub message_id: Uuid,
    pub role: String,
    pub created_at: DateTime<Utc>,
    pub content_hash: String,
    pub chunks: Vec<StoredChunk>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChatIndexFile {
    pub version: u32,
    pub embedding: EmbeddingSpec,
    pub session_id: Uuid,
    pub title: String,
    pub updated_at: DateTime<Utc>,
    pub messages: Vec<ChatMessageRecord>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DocChunkRecord {
    pub text: String,
    pub vector: String,
    pub chunk_index: usize,
    #[serde(default)]
    pub unit_key: Option<String>,
    #[serde(default)]
    pub unit_label: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IndexedFile {
    /// Workspace-relative path for scanned files, or absolute path for
    /// explicitly opened external files.
    pub path: String,
    #[serde(default)]
    pub external: bool,
    pub mtime_ms: i64,
    pub size: u64,
    pub content_hash: String,
    #[serde(default)]
    pub format: String,
    pub chunks: Vec<DocChunkRecord>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WorkspaceIndexFile {
    pub version: u32,
    pub embedding: EmbeddingSpec,
    pub workspace: String,
    pub updated_at: DateTime<Utc>,
    pub files: Vec<IndexedFile>,
}

pub struct LoadResult<T> {
    pub items: Vec<T>,
    pub errors: Vec<String>,
}

pub fn chat_dir(root: &Path) -> PathBuf {
    root.join(CHAT_DIR)
}

pub fn workspace_dir(root: &Path) -> PathBuf {
    root.join(WORKSPACE_DIR)
}

pub fn chat_file_path(root: &Path, session_id: Uuid) -> PathBuf {
    chat_dir(root).join(format!("{session_id}.json"))
}

pub fn workspace_key(workspace: &str) -> String {
    sha256_hex(workspace.as_bytes())
}

pub fn workspace_file_path(root: &Path, workspace: &str) -> PathBuf {
    workspace_dir(root).join(format!("{}.json", workspace_key(workspace)))
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut output = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut output, "{byte:02x}");
    }
    output
}

pub fn content_hash(text: &str) -> String {
    sha256_hex(text.as_bytes())
}

pub fn mtime_ms(metadata: &fs::Metadata) -> i64 {
    metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_millis().min(i64::MAX as u128) as i64)
        .unwrap_or(0)
}

pub fn read_chat_file(root: &Path, session_id: Uuid) -> Result<Option<ChatIndexFile>> {
    read_optional_json(&chat_file_path(root, session_id))
}

pub fn write_chat_file(root: &Path, file: &ChatIndexFile) -> Result<()> {
    write_json_atomic(
        &chat_dir(root),
        &chat_file_path(root, file.session_id),
        file,
    )
}

pub fn delete_chat_file(root: &Path, session_id: Uuid) -> Result<()> {
    let path = chat_file_path(root, session_id);
    match fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

pub fn read_workspace_file(root: &Path, workspace: &str) -> Result<Option<WorkspaceIndexFile>> {
    read_optional_json(&workspace_file_path(root, workspace))
}

pub fn write_workspace_file(root: &Path, file: &WorkspaceIndexFile) -> Result<()> {
    write_json_atomic(
        &workspace_dir(root),
        &workspace_file_path(root, &file.workspace),
        file,
    )
}

pub fn delete_workspace_file(root: &Path, workspace: &str) -> Result<()> {
    let path = workspace_file_path(root, workspace);
    match fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

pub fn list_chat_files(root: &Path) -> Result<LoadResult<ChatIndexFile>> {
    list_json_files(&chat_dir(root))
}

pub fn list_workspace_files(root: &Path) -> Result<LoadResult<WorkspaceIndexFile>> {
    list_json_files(&workspace_dir(root))
}

pub fn clear_chat_files(root: &Path) -> Result<()> {
    remove_json_files(&chat_dir(root))
}

pub fn clear_workspace_files(root: &Path) -> Result<()> {
    remove_json_files(&workspace_dir(root))
}

fn remove_json_files(dir: &Path) -> Result<()> {
    if !dir.exists() {
        return Ok(());
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().and_then(|extension| extension.to_str()) == Some("json") {
            match fs::remove_file(&path) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
        }
    }
    Ok(())
}

fn list_json_files<T: DeserializeOwned>(dir: &Path) -> Result<LoadResult<T>> {
    let mut items = Vec::new();
    let mut errors = Vec::new();
    if !dir.exists() {
        return Ok(LoadResult { items, errors });
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().and_then(|extension| extension.to_str()) != Some("json") {
            continue;
        }
        match read_optional_json::<T>(&path) {
            Ok(Some(item)) => items.push(item),
            Ok(None) => {}
            Err(error) => errors.push(format!("{}: {error}", path.display())),
        }
    }
    Ok(LoadResult { items, errors })
}

fn read_optional_json<T: DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    if !path.exists() {
        return Ok(None);
    }
    let text = fs::read_to_string(path)?;
    let value = serde_json::from_str(&text)
        .map_err(|error| Error::Memory(format!("无法解析索引文件 {}: {error}", path.display())))?;
    Ok(Some(value))
}

fn write_json_atomic<T: Serialize>(dir: &Path, path: &Path, value: &T) -> Result<()> {
    fs::create_dir_all(dir)?;
    let text = serde_json::to_string_pretty(value)?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, text)?;
    if path.exists() {
        let _ = fs::remove_file(path);
    }
    fs::rename(&tmp, path)?;
    Ok(())
}

pub fn encode_vector(vector: &[f32]) -> String {
    let mut bytes = Vec::with_capacity(vector.len() * 4);
    for value in vector {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

pub fn decode_vector(encoded: &str) -> Result<Vec<f32>> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .map_err(|error| Error::Memory(format!("索引向量不是合法 base64: {error}")))?;
    if bytes.len() % 4 != 0 {
        return Err(Error::Memory("索引向量长度不是 4 字节的倍数".to_string()));
    }
    let mut vector = Vec::with_capacity(bytes.len() / 4);
    for chunk in bytes.chunks_exact(4) {
        vector.push(f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
    }
    Ok(vector)
}

pub fn cosine_similarity(left: &[f32], right: &[f32]) -> f32 {
    if left.is_empty() || left.len() != right.len() {
        return 0.0;
    }
    let mut dot = 0.0f64;
    let mut left_norm = 0.0f64;
    let mut right_norm = 0.0f64;
    for (a, b) in left.iter().zip(right) {
        let a = *a as f64;
        let b = *b as f64;
        dot += a * b;
        left_norm += a * a;
        right_norm += b * b;
    }
    if left_norm == 0.0 || right_norm == 0.0 {
        return 0.0;
    }
    (dot / (left_norm.sqrt() * right_norm.sqrt())) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("minagent-memory-store-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn vectors_roundtrip_and_score() {
        let vector = vec![0.5, -0.25, 1.0];
        let encoded = encode_vector(&vector);
        assert_eq!(decode_vector(&encoded).unwrap(), vector);
        assert!((cosine_similarity(&[1.0, 0.0], &[1.0, 0.0]) - 1.0).abs() < 1e-6);
        assert_eq!(cosine_similarity(&[1.0, 0.0], &[0.0, 1.0]), 0.0);
        assert_eq!(cosine_similarity(&[1.0], &[1.0, 2.0]), 0.0);
    }

    #[test]
    fn chat_file_is_written_and_listed() {
        let root = temp_root();
        let session_id = Uuid::new_v4();
        let file = ChatIndexFile {
            version: INDEX_VERSION,
            embedding: EmbeddingSpec {
                base_url: "https://api.example.com/v1".to_string(),
                model: "embed".to_string(),
                dimensions: 2,
            },
            session_id,
            title: "测试".to_string(),
            updated_at: Utc::now(),
            messages: vec![ChatMessageRecord {
                message_id: Uuid::new_v4(),
                role: "user".to_string(),
                created_at: Utc::now(),
                content_hash: content_hash("hi"),
                chunks: vec![StoredChunk {
                    text: "hi".to_string(),
                    vector: encode_vector(&[1.0, 0.0]),
                    chunk_index: 0,
                }],
            }],
        };
        write_chat_file(&root, &file).unwrap();
        assert_eq!(read_chat_file(&root, session_id).unwrap().unwrap().title, "测试");
        assert_eq!(list_chat_files(&root).unwrap().items.len(), 1);
        delete_chat_file(&root, session_id).unwrap();
        assert!(read_chat_file(&root, session_id).unwrap().is_none());
    }

    #[test]
    fn corrupt_files_are_reported_not_fatal() {
        let root = temp_root();
        fs::create_dir_all(chat_dir(&root)).unwrap();
        fs::write(chat_dir(&root).join(format!("{}.json", Uuid::new_v4())), "{not json").unwrap();
        let loaded = list_chat_files(&root).unwrap();
        assert!(loaded.items.is_empty());
        assert_eq!(loaded.errors.len(), 1);
    }

    #[test]
    fn workspace_files_use_a_stable_hash_name() {
        let root = temp_root();
        let file = WorkspaceIndexFile {
            version: INDEX_VERSION,
            embedding: EmbeddingSpec {
                base_url: "https://api.example.com/v1".to_string(),
                model: "embed".to_string(),
                dimensions: 2,
            },
            workspace: "/tmp/ws".to_string(),
            updated_at: Utc::now(),
            files: Vec::new(),
        };
        write_workspace_file(&root, &file).unwrap();
        assert!(workspace_file_path(&root, "/tmp/ws").ends_with(format!("{}.json", workspace_key("/tmp/ws"))));
        assert_eq!(read_workspace_file(&root, "/tmp/ws").unwrap().unwrap().workspace, "/tmp/ws");
    }
}
