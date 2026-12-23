//! Local memory runtime: chat and workspace indexing, vector search, automatic
//! recall, status and cleanup.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, RwLock};

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::Serialize;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::config::{EmbeddingSpec, MemoryConfig};
use super::embed::EmbeddingClient;
use super::ingest::{self, ExtractedDocChunk, ExtractedFile};
use super::limits::{MAX_CHUNKS_PER_WORKSPACE, MAX_TEXT_FILE_BYTES};
use super::recall::{MemoryHit, MemoryRecall, MemorySource, RecallOutcome, RecallRequest};
use super::store::{
    self, cosine_similarity, decode_vector, delete_chat_file, delete_workspace_file, encode_vector,
    list_chat_files, list_workspace_files, read_chat_file, read_workspace_file, sha256_hex,
    write_chat_file, write_workspace_file, ChatIndexFile, ChatMessageRecord, DocChunkRecord,
    IndexedFile, StoredChunk, WorkspaceIndexFile, INDEX_VERSION,
};
use crate::error::{Error, Result};
use crate::session::Session;

#[derive(Clone, Debug, Serialize)]
pub struct MemoryJobStatus {
    pub kind: String,
    pub target: String,
    pub processed: usize,
    pub total: Option<usize>,
    pub state: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct WorkspaceStatus {
    pub path: String,
    pub files: usize,
    pub chunks: usize,
    pub updated_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, Serialize)]
pub struct MemoryStatus {
    pub enabled: bool,
    pub auto_recall: bool,
    pub workspace_enabled: bool,
    pub embedding_configured: bool,
    pub embedding_model: String,
    pub embedding_dimensions: Option<usize>,
    pub needs_rebuild: bool,
    pub chat_sessions: usize,
    pub chat_messages: usize,
    pub chat_chunks: usize,
    pub workspaces: Vec<WorkspaceStatus>,
    pub active_job: Option<MemoryJobStatus>,
    pub last_error: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct SessionIndexStats {
    pub messages: usize,
    pub chunks: usize,
}

#[derive(Clone, Debug, Default)]
pub struct WorkspaceIndexStats {
    pub files: usize,
    pub chunks: usize,
    pub truncated: bool,
}

pub struct MemoryRuntime {
    root: PathBuf,
    chat: RwLock<HashMap<Uuid, ChatIndexFile>>,
    chat_loaded: AtomicBool,
    chat_load_lock: Mutex<()>,
    workspaces: RwLock<HashMap<String, WorkspaceIndexFile>>,
    last_error: Mutex<Option<String>>,
}

struct PendingFile {
    path: String,
    external: bool,
    mtime_ms: i64,
    size: u64,
    content_hash: String,
    format: String,
    chunks: Vec<ExtractedDocChunk>,
}

impl MemoryRuntime {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            chat: RwLock::new(HashMap::new()),
            chat_loaded: AtomicBool::new(false),
            chat_load_lock: Mutex::new(()),
            workspaces: RwLock::new(HashMap::new()),
            last_error: Mutex::new(None),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn note_error(&self, message: impl Into<String>) {
        if let Ok(mut last_error) = self.last_error.lock() {
            *last_error = Some(message.into());
        }
    }

    pub fn clear_error(&self) {
        if let Ok(mut last_error) = self.last_error.lock() {
            *last_error = None;
        }
    }

    fn last_error(&self) -> Option<String> {
        self.last_error.lock().ok().and_then(|value| value.clone())
    }

    pub fn status(&self, config: &MemoryConfig) -> MemoryStatus {
        let mut chat_sessions = 0usize;
        let mut chat_messages = 0usize;
        let mut chat_chunks = 0usize;
        let mut needs_rebuild = false;
        let mut last_error = None;
        let mut embedding_dimensions = config.embedding.dimensions;

        match list_chat_files(&self.root) {
            Ok(result) => {
                chat_sessions = result.items.len();
                for file in &result.items {
                    chat_messages += file.messages.len();
                    chat_chunks += file.messages.iter().map(|message| message.chunks.len()).sum::<usize>();
                    if embedding_dimensions.is_none() {
                        embedding_dimensions = Some(file.embedding.dimensions);
                    }
                    if file.version != INDEX_VERSION || !config.embedding.matches_spec(&file.embedding) {
                        needs_rebuild = true;
                    }
                }
                if !result.errors.is_empty() {
                    last_error = Some(result.errors.join("; "));
                }
            }
            Err(error) => last_error = Some(error.to_string()),
        }

        let mut workspaces = Vec::new();
        match list_workspace_files(&self.root) {
            Ok(result) => {
                for file in &result.items {
                    let chunks: usize = file.files.iter().map(|entry| entry.chunks.len()).sum();
                    if embedding_dimensions.is_none() {
                        embedding_dimensions = Some(file.embedding.dimensions);
                    }
                    workspaces.push(WorkspaceStatus {
                        path: file.workspace.clone(),
                        files: file.files.len(),
                        chunks,
                        updated_at: Some(file.updated_at),
                    });
                    if file.version != INDEX_VERSION || !config.embedding.matches_spec(&file.embedding) {
                        needs_rebuild = true;
                    }
                }
                if !result.errors.is_empty() {
                    let extra = result.errors.join("; ");
                    last_error = Some(match last_error {
                        Some(previous) => format!("{previous}; {extra}"),
                        None => extra,
                    });
                }
            }
            Err(error) => last_error = Some(error.to_string()),
        }
        workspaces.sort_by(|a, b| a.path.cmp(&b.path));

        MemoryStatus {
            enabled: config.enabled,
            auto_recall: config.auto_recall,
            workspace_enabled: config.workspace.enabled,
            embedding_configured: config.embedding.validate().is_ok(),
            embedding_model: config.embedding.model.clone(),
            embedding_dimensions,
            needs_rebuild,
            chat_sessions,
            chat_messages,
            chat_chunks,
            workspaces,
            active_job: None,
            last_error: last_error.or_else(|| self.last_error()),
        }
    }

    pub fn delete_session(&self, session_id: Uuid) -> Result<()> {
        delete_chat_file(&self.root, session_id)?;
        if let Ok(mut cache) = self.chat.write() {
            cache.remove(&session_id);
        }
        Ok(())
    }

    pub fn update_session_title(&self, session_id: Uuid, title: &str) -> Result<()> {
        let Some(mut file) = read_chat_file(&self.root, session_id)? else {
            return Ok(());
        };
        if file.title == title {
            return Ok(());
        }
        file.title = title.to_string();
        file.updated_at = Utc::now();
        write_chat_file(&self.root, &file)?;
        if self.chat_loaded.load(Ordering::Acquire) {
            if let Ok(mut cache) = self.chat.write() {
                cache.insert(session_id, file);
            }
        }
        Ok(())
    }

    pub fn clear_chat(&self) -> Result<()> {
        store::clear_chat_files(&self.root)?;
        if let Ok(mut cache) = self.chat.write() {
            cache.clear();
        }
        self.chat_loaded.store(true, Ordering::Release);
        Ok(())
    }

    pub fn clear_workspace(&self, workspace: &str) -> Result<()> {
        let workspace = canonical_or_self(workspace);
        delete_workspace_file(&self.root, &workspace)?;
        if let Ok(mut cache) = self.workspaces.write() {
            cache.remove(&workspace);
        }
        Ok(())
    }

    pub fn clear_all_workspaces(&self) -> Result<()> {
        store::clear_workspace_files(&self.root)?;
        if let Ok(mut cache) = self.workspaces.write() {
            cache.clear();
        }
        Ok(())
    }

    fn ensure_chat_loaded(&self) {
        if self.chat_loaded.load(Ordering::Acquire) {
            return;
        }
        let _guard = self.chat_load_lock.lock().unwrap_or_else(|error| error.into_inner());
        if self.chat_loaded.load(Ordering::Acquire) {
            return;
        }
        match list_chat_files(&self.root) {
            Ok(result) => {
                if !result.errors.is_empty() {
                    self.note_error(result.errors.join("; "));
                }
                if let Ok(mut cache) = self.chat.write() {
                    for file in result.items {
                        cache.insert(file.session_id, file);
                    }
                }
                self.chat_loaded.store(true, Ordering::Release);
            }
            Err(error) => self.note_error(error.to_string()),
        }
    }

    fn load_workspace_file(&self, workspace: &str) -> Result<Option<WorkspaceIndexFile>> {
        if let Ok(cache) = self.workspaces.read() {
            if let Some(file) = cache.get(workspace) {
                return Ok(Some(file.clone()));
            }
        }
        let file = read_workspace_file(&self.root, workspace)?;
        if let Some(file) = &file {
            if let Ok(mut cache) = self.workspaces.write() {
                cache.insert(workspace.to_string(), file.clone());
            }
        }
        Ok(file)
    }

    async fn embed_query(&self, config: &MemoryConfig, query: &str) -> Result<Vec<f32>> {
        let client = EmbeddingClient::new(&config.embedding)?;
        let vectors = client.embed(&[query.to_string()]).await?;
        vectors
            .into_iter()
            .next()
            .filter(|vector| !vector.is_empty())
            .ok_or_else(|| Error::Memory("embedding 没有返回查询向量".to_string()))
    }

    async fn search_chat_with_vector(
        &self,
        config: &MemoryConfig,
        vector: &[f32],
        query: &str,
        limit: usize,
        excluded_session: Option<Uuid>,
    ) -> Result<Vec<MemoryHit>> {
        self.ensure_chat_loaded();
        let cache = self.chat.read().map_err(|_| Error::Memory("聊天索引缓存锁失败".to_string()))?;
        let mut hits = Vec::new();
        for file in cache.values() {
            if file.version != INDEX_VERSION || !config.embedding.matches_spec(&file.embedding) {
                return Err(Error::Memory(
                    "聊天记忆索引与当前 embedding 配置不一致，请重建记忆索引".to_string(),
                ));
            }
            if vector.len() != file.embedding.dimensions {
                return Err(Error::Memory(
                    "聊天记忆索引维度与当前 embedding 不一致，请重建记忆索引".to_string(),
                ));
            }
            if excluded_session == Some(file.session_id) {
                continue;
            }
            for message in &file.messages {
                for chunk in &message.chunks {
                    let stored = decode_vector(&chunk.vector)?;
                    let similarity = cosine_similarity(vector, &stored);
                    if similarity < config.recall.min_similarity {
                        continue;
                    }
                    hits.push(MemoryHit {
                        source: MemorySource::Chat,
                        score: similarity + 0.05 * lexical_overlap(query, &chunk.text),
                        text: chunk.text.clone(),
                        session_id: Some(file.session_id),
                        session_title: Some(file.title.clone()),
                        message_id: Some(message.message_id),
                        role: Some(message.role.clone()),
                        created_at: Some(message.created_at),
                        path: None,
                        unit: None,
                    });
                }
            }
        }
        hits.sort_by(|left, right| right.score.partial_cmp(&left.score).unwrap_or(std::cmp::Ordering::Equal));
        hits.truncate(limit);
        Ok(hits)
    }

    async fn search_workspace_with_vector(
        &self,
        config: &MemoryConfig,
        workspace: &Path,
        vector: &[f32],
        query: &str,
        path_filter: Option<&str>,
        limit: usize,
    ) -> Result<Vec<MemoryHit>> {
        if !config.workspace.enabled {
            return Ok(Vec::new());
        }
        let workspace = canonical_or_path(workspace);
        let key = workspace.to_string_lossy().to_string();
        let Some(file) = self.load_workspace_file(&key)? else {
            return Ok(Vec::new());
        };
        if file.version != INDEX_VERSION || !config.embedding.matches_spec(&file.embedding) {
            return Err(Error::Memory(
                "工作区索引与当前 embedding 配置不一致，请重建该工作区的索引".to_string(),
            ));
        }
        if vector.len() != file.embedding.dimensions {
            return Err(Error::Memory(
                "工作区索引维度与当前 embedding 不一致，请重建该工作区的索引".to_string(),
            ));
        }
        let filter = path_filter.map(str::trim).filter(|value| !value.is_empty());
        let mut hits = Vec::new();
        for entry in &file.files {
            if let Some(filter) = filter {
                if !entry.path.starts_with(filter) && !entry.path.contains(filter) {
                    continue;
                }
            }
            for chunk in &entry.chunks {
                let stored = decode_vector(&chunk.vector)?;
                let similarity = cosine_similarity(vector, &stored);
                if similarity < config.recall.min_similarity {
                    continue;
                }
                hits.push(MemoryHit {
                    source: MemorySource::Workspace,
                    score: similarity + 0.05 * lexical_overlap(query, &chunk.text),
                    text: chunk.text.clone(),
                    session_id: None,
                    session_title: None,
                    message_id: None,
                    role: None,
                    created_at: None,
                    path: Some(entry.path.clone()),
                    unit: chunk.unit_label.clone().or_else(|| chunk.unit_key.clone()),
                });
            }
        }
        hits.sort_by(|left, right| right.score.partial_cmp(&left.score).unwrap_or(std::cmp::Ordering::Equal));
        hits.truncate(limit);
        Ok(hits)
    }

    pub async fn search_chat(
        &self,
        config: &MemoryConfig,
        query: &str,
        limit: usize,
    ) -> Result<Vec<MemoryHit>> {
        if !config.enabled {
            return Ok(Vec::new());
        }
        let vector = self.embed_query(config, query).await?;
        self.search_chat_with_vector(config, &vector, query, limit, None)
            .await
    }

    pub async fn search_workspace(
        &self,
        config: &MemoryConfig,
        workspace: &Path,
        query: &str,
        path_filter: Option<&str>,
        limit: usize,
    ) -> Result<Vec<MemoryHit>> {
        if !config.enabled {
            return Ok(Vec::new());
        }
        let vector = self.embed_query(config, query).await?;
        self.search_workspace_with_vector(config, workspace, &vector, query, path_filter, limit)
            .await
    }

    pub async fn index_session(
        &self,
        config: &MemoryConfig,
        session: &Session,
    ) -> Result<SessionIndexStats> {
        if !config.enabled {
            return Ok(SessionIndexStats::default());
        }
        let existing = match read_chat_file(&self.root, session.id) {
            Ok(file) => file,
            Err(error) => {
                self.note_error(error.to_string());
                None
            }
        };
        if let Some(file) = &existing {
            if file.version != INDEX_VERSION || !config.embedding.matches_spec(&file.embedding) {
                return Err(Error::Memory(
                    "聊天记忆索引与当前 embedding 配置不一致，请重建记忆索引".to_string(),
                ));
            }
        }
        let extracted = ingest::extract_session_messages(session);
        if extracted.is_empty() && existing.is_none() {
            return Ok(SessionIndexStats::default());
        }
        let existing_records: HashMap<Uuid, ChatMessageRecord> = existing
            .as_ref()
            .map(|file| {
                file.messages
                    .iter()
                    .cloned()
                    .map(|message| (message.message_id, message))
                    .collect()
            })
            .unwrap_or_default();
        let mut reused = HashMap::new();
        let mut pending = Vec::new();
        for message in &extracted {
            match existing_records.get(&message.message_id) {
                Some(record) if record.content_hash == message.content_hash => {
                    reused.insert(message.message_id, record.clone());
                }
                _ => pending.push(message),
            }
        }
        let mut texts = Vec::new();
        for message in &pending {
            texts.extend(message.chunks.iter().cloned());
        }
        let vectors = if texts.is_empty() {
            Vec::new()
        } else {
            EmbeddingClient::new(&config.embedding)?
                .embed(&texts)
                .await?
        };
        let mut vectors = vectors.into_iter();
        let mut pending_records = HashMap::new();
        let mut actual_dimensions = None;
        for message in &pending {
            let mut chunks = Vec::with_capacity(message.chunks.len());
            for (index, text) in message.chunks.iter().enumerate() {
                let vector = vectors
                    .next()
                    .ok_or_else(|| Error::Memory("embedding 返回数量不足".to_string()))?;
                if vector.is_empty() {
                    return Err(Error::Memory("embedding 返回了空向量".to_string()));
                }
                if let Some(dimensions) = actual_dimensions {
                    if dimensions != vector.len() {
                        return Err(Error::Memory(
                            "embedding 批次内向量维度不一致".to_string(),
                        ));
                    }
                } else {
                    actual_dimensions = Some(vector.len());
                }
                chunks.push(StoredChunk {
                    text: text.clone(),
                    vector: encode_vector(&vector),
                    chunk_index: index,
                });
            }
            pending_records.insert(
                message.message_id,
                ChatMessageRecord {
                    message_id: message.message_id,
                    role: message.role.clone(),
                    created_at: message.created_at,
                    content_hash: message.content_hash.clone(),
                    chunks,
                },
            );
        }
        let dimensions = actual_dimensions
            .or_else(|| existing.as_ref().map(|file| file.embedding.dimensions))
            .ok_or_else(|| Error::Memory("没有可索引的消息".to_string()))?;
        if let Some(file) = &existing {
            if file.embedding.dimensions != dimensions {
                return Err(Error::Memory(
                    "embedding 维度与已有聊天索引不一致，请重建记忆索引".to_string(),
                ));
            }
        }
        if let Some(expected) = config.embedding.dimensions {
            if expected != dimensions {
                return Err(Error::Memory(format!(
                    "embedding 返回维度 {dimensions} 与配置的 {expected} 不一致"
                )));
            }
        }
        let spec = existing
            .as_ref()
            .map(|file| file.embedding.clone())
            .unwrap_or(EmbeddingSpec {
                base_url: config.embedding.normalized_base_url(),
                model: config.embedding.model.trim().to_string(),
                dimensions,
            });
        let mut seen = HashSet::new();
        let mut records = Vec::new();
        for message in &extracted {
            seen.insert(message.message_id);
            if let Some(record) = reused
                .get(&message.message_id)
                .or_else(|| pending_records.get(&message.message_id))
            {
                records.push(record.clone());
            }
        }
        for record in existing_records.values() {
            if !seen.contains(&record.message_id) {
                records.push(record.clone());
            }
        }
        records.sort_by_key(|record| record.created_at);
        let messages = records.len();
        let chunks = records.iter().map(|record| record.chunks.len()).sum();
        let file = ChatIndexFile {
            version: INDEX_VERSION,
            embedding: spec,
            session_id: session.id,
            title: session.title.clone(),
            updated_at: Utc::now(),
            messages: records,
        };
        write_chat_file(&self.root, &file)?;
        if self.chat_loaded.load(Ordering::Acquire) {
            if let Ok(mut cache) = self.chat.write() {
                cache.insert(session.id, file);
            }
        }
        Ok(SessionIndexStats { messages, chunks })
    }

    pub async fn index_workspace(
        &self,
        config: &MemoryConfig,
        workspace: &Path,
        extra_files: &[PathBuf],
        cancel: &CancellationToken,
    ) -> Result<WorkspaceIndexStats> {
        if !config.enabled || !config.workspace.enabled {
            return Ok(WorkspaceIndexStats::default());
        }
        let workspace = fs::canonicalize(workspace)
            .map_err(|error| Error::Memory(format!("无法访问工作区 {}: {error}", workspace.display())))?;
        let workspace_key = workspace.to_string_lossy().to_string();
        let existing = match self.load_workspace_file(&workspace_key) {
            Ok(file) => file,
            Err(error) => {
                self.note_error(error.to_string());
                None
            }
        };
        if let Some(file) = &existing {
            if file.version != INDEX_VERSION || !config.embedding.matches_spec(&file.embedding) {
                return Err(Error::Memory(
                    "工作区索引与当前 embedding 配置不一致，请重建该工作区的索引".to_string(),
                ));
            }
        }
        let scan_workspace = workspace.clone();
        let scan = tokio::task::spawn_blocking(move || ingest::scan_workspace(&scan_workspace))
            .await
            .map_err(|error| Error::Memory(format!("扫描工作区线程失败: {error}")))?;
        if cancel.is_cancelled() {
            return Err(Error::Canceled);
        }
        if !scan.errors.is_empty() {
            self.note_error(scan.errors.join("; "));
        }
        let mut existing_files: HashMap<String, IndexedFile> = existing
            .as_ref()
            .map(|file| {
                file.files
                    .iter()
                    .cloned()
                    .map(|entry| (entry.path.clone(), entry))
                    .collect()
            })
            .unwrap_or_default();
        let mut retained = Vec::new();
        let mut pending = Vec::new();
        let mut wanted = HashSet::new();

        for file in scan.files {
            if cancel.is_cancelled() {
                return Err(Error::Canceled);
            }
            wanted.insert(file.relative_path.clone());
            let old = existing_files.remove(&file.relative_path);
            if let Some(old) = &old {
                if !old.external
                    && old.mtime_ms == file.mtime_ms
                    && old.size == file.size
                    && !old.chunks.is_empty()
                {
                    retained.push(old.clone());
                    continue;
                }
            }
            match pending_file(&file.absolute_path, &file.relative_path, false).await {
                Ok(Some(file)) => pending.push(file),
                Ok(None) => {}
                Err(error) => {
                    self.note_error(error.to_string());
                    if let Some(old) = old {
                        retained.push(old);
                    }
                }
            }
        }

        for extra in extra_files {
            let canonical = match fs::canonicalize(extra) {
                Ok(path) => path,
                Err(error) => {
                    self.note_error(format!("无法访问文件 {}: {error}", extra.display()));
                    continue;
                }
            };
            let (display, external) = if let Ok(relative) = canonical.strip_prefix(&workspace) {
                (relative.to_string_lossy().replace('\\', "/"), false)
            } else {
                (canonical.to_string_lossy().to_string(), true)
            };
            if wanted.contains(&display) {
                continue;
            }
            wanted.insert(display.clone());
            let old = existing_files.remove(&display);
            if let Some(old) = &old {
                if old.external == external
                    && old.mtime_ms == metadata_mtime_ms(&canonical)
                    && old.size == metadata_size(&canonical)
                    && !old.chunks.is_empty()
                {
                    retained.push(old.clone());
                    continue;
                }
            }
            match pending_file(&canonical, &display, external).await {
                Ok(Some(file)) => pending.push(file),
                Ok(None) => {}
                Err(error) => {
                    self.note_error(error.to_string());
                    if let Some(old) = old {
                        retained.push(old);
                    }
                }
            }
        }

        for (path, old) in existing_files {
            if old.external && !wanted.contains(&path) && Path::new(&path).is_file() {
                retained.push(old);
            }
        }

        let retained_chunks: usize = retained.iter().map(|file| file.chunks.len()).sum();
        let remaining = MAX_CHUNKS_PER_WORKSPACE.saturating_sub(retained_chunks);
        let mut used = 0usize;
        let mut allowed = Vec::new();
        let mut truncated = scan.truncated;
        for file in pending {
            if used + file.chunks.len() > remaining {
                truncated = true;
                break;
            }
            used += file.chunks.len();
            allowed.push(file);
        }

        let texts: Vec<String> = allowed
            .iter()
            .flat_map(|file| file.chunks.iter().map(|chunk| chunk.text.clone()))
            .collect();
        let vectors = if texts.is_empty() {
            Vec::new()
        } else {
            EmbeddingClient::new(&config.embedding)?
                .embed(&texts)
                .await?
        };
        let mut vectors = vectors.into_iter();
        let mut built = Vec::new();
        let mut dimensions = existing.as_ref().map(|file| file.embedding.dimensions);
        for file in allowed {
            let mut chunks = Vec::with_capacity(file.chunks.len());
            for (index, chunk) in file.chunks.into_iter().enumerate() {
                let vector = vectors
                    .next()
                    .ok_or_else(|| Error::Memory("embedding 返回数量不足".to_string()))?;
                if let Some(dimensions) = dimensions {
                    if dimensions != vector.len() {
                        return Err(Error::Memory(
                            "embedding 维度与已有工作区索引不一致，请重建该工作区的索引"
                                .to_string(),
                        ));
                    }
                } else {
                    dimensions = Some(vector.len());
                }
                chunks.push(DocChunkRecord {
                    text: chunk.text,
                    vector: encode_vector(&vector),
                    chunk_index: index,
                    unit_key: chunk.unit_key,
                    unit_label: chunk.unit_label,
                });
            }
            built.push(IndexedFile {
                path: file.path,
                external: file.external,
                mtime_ms: file.mtime_ms,
                size: file.size,
                content_hash: file.content_hash,
                format: file.format,
                chunks,
            });
        }
        if let Some(expected) = config.embedding.dimensions {
            if let Some(dimensions) = dimensions {
                if expected != dimensions {
                    return Err(Error::Memory(format!(
                        "embedding 返回维度 {dimensions} 与配置的 {expected} 不一致"
                    )));
                }
            }
        }
        let mut files = retained;
        files.extend(built);
        files.sort_by(|left, right| left.path.cmp(&right.path));
        if existing.is_none() && files.is_empty() {
            return Ok(WorkspaceIndexStats {
                files: 0,
                chunks: 0,
                truncated,
            });
        }
        let spec = existing
            .as_ref()
            .map(|file| file.embedding.clone())
            .or_else(|| {
                dimensions.map(|dimensions| EmbeddingSpec {
                    base_url: config.embedding.normalized_base_url(),
                    model: config.embedding.model.trim().to_string(),
                    dimensions,
                })
            });
        let Some(spec) = spec else {
            return Ok(WorkspaceIndexStats {
                files: 0,
                chunks: 0,
                truncated,
            });
        };
        let file = WorkspaceIndexFile {
            version: INDEX_VERSION,
            embedding: spec,
            workspace: workspace_key.clone(),
            updated_at: Utc::now(),
            files,
        };
        let stats = WorkspaceIndexStats {
            files: file.files.len(),
            chunks: file.files.iter().map(|entry| entry.chunks.len()).sum(),
            truncated,
        };
        write_workspace_file(&self.root, &file)?;
        if let Ok(mut cache) = self.workspaces.write() {
            cache.insert(workspace_key, file);
        }
        Ok(stats)
    }

    pub async fn index_file(
        &self,
        config: &MemoryConfig,
        workspace: &Path,
        file_path: &Path,
    ) -> Result<WorkspaceIndexStats> {
        if !config.enabled || !config.workspace.enabled {
            return Ok(WorkspaceIndexStats::default());
        }
        let workspace = fs::canonicalize(workspace)
            .map_err(|error| Error::Memory(format!("无法访问工作区 {}: {error}", workspace.display())))?;
        let canonical = fs::canonicalize(file_path)
            .map_err(|error| Error::Memory(format!("无法访问文件 {}: {error}", file_path.display())))?;
        let workspace_key = workspace.to_string_lossy().to_string();
        let existing = match self.load_workspace_file(&workspace_key) {
            Ok(file) => file,
            Err(error) => {
                self.note_error(error.to_string());
                None
            }
        };
        if let Some(file) = &existing {
            if file.version != INDEX_VERSION || !config.embedding.matches_spec(&file.embedding) {
                return Err(Error::Memory(
                    "工作区索引与当前 embedding 配置不一致，请重建该工作区的索引".to_string(),
                ));
            }
        }
        let (display, external) = if let Ok(relative) = canonical.strip_prefix(&workspace) {
            (relative.to_string_lossy().replace('\\', "/"), false)
        } else {
            (canonical.to_string_lossy().to_string(), true)
        };
        let mut files: Vec<IndexedFile> = existing
            .as_ref()
            .map(|file| file.files.clone())
            .unwrap_or_default();
        if let Some(old) = files.iter().find(|entry| entry.path == display) {
            if old.external == external
                && old.mtime_ms == metadata_mtime_ms(&canonical)
                && old.size == metadata_size(&canonical)
                && !old.chunks.is_empty()
            {
                return Ok(WorkspaceIndexStats {
                    files: files.len(),
                    chunks: files.iter().map(|file| file.chunks.len()).sum(),
                    truncated: false,
                });
            }
        }
        let pending = pending_file(&canonical, &display, external).await?;
        files.retain(|entry| entry.path != display);
        if let Some(pending) = &pending {
            let current: usize = files.iter().map(|file| file.chunks.len()).sum();
            if current.saturating_add(pending.chunks.len()) > MAX_CHUNKS_PER_WORKSPACE {
                return Err(Error::Memory(format!(
                    "工作区索引超过上限（最多 {MAX_CHUNKS_PER_WORKSPACE} 个片段）"
                )));
            }
        }
        let mut dimensions = existing.as_ref().map(|file| file.embedding.dimensions);
        if let Some(pending) = pending {
            let texts: Vec<String> = pending.chunks.iter().map(|chunk| chunk.text.clone()).collect();
            let vectors = EmbeddingClient::new(&config.embedding)?
                .embed(&texts)
                .await?;
            if vectors.len() != pending.chunks.len() {
                return Err(Error::Memory("embedding 返回数量不足".to_string()));
            }
            let mut chunks = Vec::with_capacity(pending.chunks.len());
            for (index, (chunk, vector)) in pending
                .chunks
                .into_iter()
                .zip(vectors.into_iter())
                .enumerate()
            {
                if let Some(dimensions) = dimensions {
                    if dimensions != vector.len() {
                        return Err(Error::Memory(
                            "embedding 维度与已有工作区索引不一致，请重建该工作区的索引"
                                .to_string(),
                        ));
                    }
                } else {
                    dimensions = Some(vector.len());
                }
                chunks.push(DocChunkRecord {
                    text: chunk.text,
                    vector: encode_vector(&vector),
                    chunk_index: index,
                    unit_key: chunk.unit_key,
                    unit_label: chunk.unit_label,
                });
            }
            files.push(IndexedFile {
                path: pending.path,
                external: pending.external,
                mtime_ms: pending.mtime_ms,
                size: pending.size,
                content_hash: pending.content_hash,
                format: pending.format,
                chunks,
            });
        }
        files.sort_by(|left, right| left.path.cmp(&right.path));
        if existing.is_none() && files.is_empty() {
            return Ok(WorkspaceIndexStats::default());
        }
        let spec = existing
            .as_ref()
            .map(|file| file.embedding.clone())
            .or_else(|| {
                dimensions.map(|dimensions| EmbeddingSpec {
                    base_url: config.embedding.normalized_base_url(),
                    model: config.embedding.model.trim().to_string(),
                    dimensions,
                })
            });
        let Some(spec) = spec else {
            return Ok(WorkspaceIndexStats::default());
        };
        let file = WorkspaceIndexFile {
            version: INDEX_VERSION,
            embedding: spec,
            workspace: workspace_key.clone(),
            updated_at: Utc::now(),
            files,
        };
        let stats = WorkspaceIndexStats {
            files: file.files.len(),
            chunks: file.files.iter().map(|entry| entry.chunks.len()).sum(),
            truncated: false,
        };
        write_workspace_file(&self.root, &file)?;
        if let Ok(mut cache) = self.workspaces.write() {
            cache.insert(workspace_key, file);
        }
        Ok(stats)
    }
}

#[async_trait]
impl MemoryRecall for MemoryRuntime {
    async fn recall(&self, request: RecallRequest) -> Result<RecallOutcome> {
        if !request.config.enabled || request.query.trim().is_empty() {
            return Ok(RecallOutcome::default());
        }
        let vector = self.embed_query(&request.config, &request.query).await?;
        let excluded = if request.exclude_current_session {
            request.current_session
        } else {
            None
        };
        let chat = match self
            .search_chat_with_vector(
                &request.config,
                &vector,
                &request.query,
                request.config.recall.chat_top_k,
                excluded,
            )
            .await
        {
            Ok(hits) => hits,
            Err(error) => {
                self.note_error(error.to_string());
                Vec::new()
            }
        };
        let workspace = match request.workspace.as_deref() {
            Some(workspace) if request.config.workspace.enabled => match self
                .search_workspace_with_vector(
                    &request.config,
                    workspace,
                    &vector,
                    &request.query,
                    None,
                    request.config.recall.workspace_top_k,
                )
                .await
            {
                Ok(hits) => hits,
                Err(error) => {
                    self.note_error(error.to_string());
                    Vec::new()
                }
            },
            _ => Vec::new(),
        };
        Ok(RecallOutcome { chat, workspace })
    }
}

async fn pending_file(
    absolute_path: &Path,
    display_path: &str,
    external: bool,
) -> Result<Option<PendingFile>> {
    let metadata = fs::metadata(absolute_path)?;
    if metadata.len() > MAX_TEXT_FILE_BYTES && is_text_file(absolute_path) {
        return Err(Error::Memory(format!(
            "{} 超过文本索引大小上限（{} 字节）",
            absolute_path.display(),
            MAX_TEXT_FILE_BYTES
        )));
    }
    let bytes = fs::read(absolute_path)?;
    let content_hash = sha256_hex(&bytes);
    let path = absolute_path.to_path_buf();
    let extracted: ExtractedFile =
        tokio::task::spawn_blocking(move || ingest::extract_file(&path))
            .await
            .map_err(|error| Error::Memory(format!("提取文件线程失败: {error}")))??;
    if extracted.chunks.is_empty() {
        return Ok(None);
    }
    Ok(Some(PendingFile {
        path: display_path.to_string(),
        external,
        mtime_ms: store::mtime_ms(&metadata),
        size: metadata.len(),
        content_hash,
        format: extracted.format,
        chunks: extracted.chunks,
    }))
}

fn is_text_file(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| {
            matches!(
                extension.to_ascii_lowercase().as_str(),
                "md" | "markdown" | "txt" | "rst" | "csv" | "json" | "jsonl" | "yaml" | "yml"
                    | "toml" | "ini" | "cfg" | "conf" | "log" | "xml" | "html" | "htm"
                    | "css" | "js" | "mjs" | "cjs" | "ts" | "tsx" | "jsx" | "py" | "rs"
                    | "go" | "java" | "kt" | "kts" | "c" | "h" | "cc" | "cpp" | "hpp"
                    | "cs" | "rb" | "php" | "sh" | "bash" | "zsh" | "sql" | "tex" | "bib"
            )
        })
        .unwrap_or(false)
}

fn metadata_mtime_ms(path: &Path) -> i64 {
    fs::metadata(path)
        .map(|metadata| store::mtime_ms(&metadata))
        .unwrap_or(0)
}

fn metadata_size(path: &Path) -> u64 {
    fs::metadata(path).map(|metadata| metadata.len()).unwrap_or(0)
}

fn canonical_or_self(path: &str) -> String {
    fs::canonicalize(path)
        .map(|path| path.to_string_lossy().to_string())
        .unwrap_or_else(|_| path.to_string())
}

fn canonical_or_path(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn lexical_overlap(query: &str, text: &str) -> f32 {
    let terms = query_terms(query);
    if terms.is_empty() {
        return 0.0;
    }
    let haystack = text.to_lowercase();
    let hits = terms.iter().filter(|term| haystack.contains(term.as_str())).count();
    hits as f32 / terms.len() as f32
}

fn query_terms(query: &str) -> Vec<String> {
    let mut terms = Vec::new();
    let mut current = String::new();
    let mut cjk_run: Vec<char> = Vec::new();
    let flush_word = |current: &mut String, terms: &mut Vec<String>| {
        let value = current.trim().to_lowercase();
        if value.chars().count() >= 2 {
            terms.push(value);
        }
        current.clear();
    };
    let flush_cjk = |run: &mut Vec<char>, terms: &mut Vec<String>| {
        if run.len() == 1 {
            terms.push(run[0].to_string());
        } else if run.len() > 1 {
            for pair in run.windows(2) {
                terms.push(pair.iter().collect());
            }
        }
        run.clear();
    };
    for character in query.chars() {
        if is_cjk(character) {
            flush_word(&mut current, &mut terms);
            cjk_run.push(character);
        } else if character.is_ascii_alphanumeric() || character == '_' {
            flush_cjk(&mut cjk_run, &mut terms);
            current.push(character);
        } else {
            flush_word(&mut current, &mut terms);
            flush_cjk(&mut cjk_run, &mut terms);
        }
    }
    flush_word(&mut current, &mut terms);
    flush_cjk(&mut cjk_run, &mut terms);
    let mut seen = HashSet::new();
    terms.retain(|term| seen.insert(term.clone()));
    terms.truncate(32);
    terms
}

fn is_cjk(character: char) -> bool {
    matches!(character as u32, 0x4E00..=0x9FFF | 0x3400..=0x4DBF)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn start_embedding_server(expected_requests: usize) -> (String, std::thread::JoinHandle<()>) {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let address = server.server_addr().to_ip().unwrap();
        let handle = std::thread::spawn(move || {
            for _ in 0..expected_requests {
                let mut request = server.recv().unwrap();
                let mut body = String::new();
                request.as_reader().read_to_string(&mut body).unwrap();
                let value: Value = serde_json::from_str(&body).unwrap();
                let inputs = value["input"].as_array().cloned().unwrap_or_default();
                let data: Vec<Value> = inputs
                    .iter()
                    .enumerate()
                    .map(|(index, input)| {
                        let text = input.as_str().unwrap_or_default();
                        let vector = if text.contains("apple") {
                            vec![1.0, 0.0]
                        } else if text.contains("banana") {
                            vec![0.0, 1.0]
                        } else {
                            vec![0.5, 0.5]
                        };
                        json!({ "index": index, "embedding": vector })
                    })
                    .collect();
                let response = tiny_http::Response::from_string(
                    json!({ "data": data }).to_string(),
                )
                .with_header(
                    tiny_http::Header::from_bytes("content-type", "application/json").unwrap(),
                );
                request.respond(response).unwrap();
            }
        });
        (format!("http://{address}/v1"), handle)
    }

    fn test_config(base_url: String) -> MemoryConfig {
        let mut config = MemoryConfig::default();
        config.enabled = true;
        config.embedding.base_url = base_url;
        config.embedding.api_key = "test-key".to_string();
        config.embedding.model = "test-embed".to_string();
        config.embedding.dimensions = Some(2);
        config.embedding.batch_size = 32;
        config.recall.min_similarity = 0.2;
        config
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("minagent-memory-{name}-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[tokio::test]
    async fn indexes_chat_globally_and_excludes_the_current_session_on_recall() {
        let root = temp_dir("runtime-chat");
        let (base_url, server) = start_embedding_server(4);
        let config = test_config(base_url);
        let runtime = MemoryRuntime::new(&root);

        let mut first = Session::new("/tmp/workspace-a");
        first.append_user("I like apple pie".to_string());
        first.append_assistant("apple is my favorite fruit".to_string(), None, Vec::new());
        let mut second = Session::new("/tmp/workspace-b");
        second.append_user("banana bread recipe".to_string());
        runtime.index_session(&config, &first).await.unwrap();
        runtime.index_session(&config, &second).await.unwrap();

        let outcome = runtime
            .recall(RecallRequest {
                config: config.clone(),
                query: "apple".to_string(),
                current_session: Some(second.id),
                workspace: None,
                exclude_current_session: true,
            })
            .await
            .unwrap();
        assert!(!outcome.chat.is_empty());
        assert!(outcome
            .chat
            .iter()
            .all(|hit| hit.session_id == Some(first.id)));

        let explicit = runtime.search_chat(&config, "banana", 5).await.unwrap();
        assert!(explicit.iter().any(|hit| hit.session_id == Some(second.id)));

        let mut changed = config.clone();
        changed.embedding.model = "another-model".to_string();
        assert!(runtime.status(&changed).needs_rebuild);
        server.join().unwrap();
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn workspace_indexes_are_isolated_and_support_incremental_rescan() {
        let root = temp_dir("runtime-workspace");
        let workspace_a = temp_dir("workspace-a");
        let workspace_b = temp_dir("workspace-b");
        fs::write(workspace_a.join("notes.md"), "apple project notes").unwrap();
        fs::write(workspace_b.join("notes.md"), "banana project notes").unwrap();
        let (base_url, server) = start_embedding_server(4);
        let config = test_config(base_url);
        let runtime = MemoryRuntime::new(&root);
        let cancel = CancellationToken::new();

        runtime
            .index_workspace(&config, &workspace_a, &[], &cancel)
            .await
            .unwrap();
        runtime
            .index_workspace(&config, &workspace_b, &[], &cancel)
            .await
            .unwrap();
        let hits = runtime
            .search_workspace(&config, &workspace_a, "apple", None, 5)
            .await
            .unwrap();
        assert!(!hits.is_empty());
        assert!(hits
            .iter()
            .all(|hit| hit.text.contains("apple") && !hit.text.contains("banana")));

        fs::remove_file(workspace_a.join("notes.md")).unwrap();
        runtime
            .index_workspace(&config, &workspace_a, &[], &cancel)
            .await
            .unwrap();
        let hits = runtime
            .search_workspace(&config, &workspace_a, "apple", None, 5)
            .await
            .unwrap();
        assert!(hits.is_empty());
        server.join().unwrap();
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&workspace_a);
        let _ = fs::remove_dir_all(&workspace_b);
    }
}
