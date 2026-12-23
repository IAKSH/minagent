//! Background indexing queues for chat memory and workspace documents.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};
use tokio_util::sync::CancellationToken;
use tauri::AppHandle;
use uuid::Uuid;

use minagent_core::memory::{MemoryConfig, MemoryJobStatus, MemoryRuntime, MemoryStatus};
use minagent_core::SessionStore;

use crate::events;

#[derive(Clone)]
pub struct MemoryIndexer {
    chat_tx: UnboundedSender<SessionJob>,
    workspace_tx: UnboundedSender<WorkspaceJob>,
    active: Arc<Mutex<Option<MemoryJobStatus>>>,
    chat_pending: Arc<Mutex<HashSet<Uuid>>>,
    workspace_pending: Arc<Mutex<HashSet<PathBuf>>>,
    enabled: Arc<AtomicBool>,
}

struct SessionJob {
    session_id: Uuid,
    config: MemoryConfig,
}

struct WorkspaceJob {
    workspace: PathBuf,
    config: MemoryConfig,
    scan: bool,
    files: Vec<PathBuf>,
}

impl MemoryIndexer {
    pub fn spawn(
        app: AppHandle,
        sessions: SessionStore,
        memory: Arc<MemoryRuntime>,
        enabled: bool,
    ) -> Self {
        let (chat_tx, mut chat_rx) = unbounded_channel::<SessionJob>();
        let (workspace_tx, mut workspace_rx) = unbounded_channel::<WorkspaceJob>();
        let active = Arc::new(Mutex::new(None));
        let chat_pending = Arc::new(Mutex::new(HashSet::new()));
        let workspace_pending = Arc::new(Mutex::new(HashSet::new()));
        let enabled = Arc::new(AtomicBool::new(enabled));

        {
            let app = app.clone();
            let sessions = sessions.clone();
            let memory = memory.clone();
            let active = active.clone();
            let pending = chat_pending.clone();
            let enabled = enabled.clone();
            tauri::async_runtime::spawn(async move {
                while let Some(job) = chat_rx.recv().await {
                    if let Ok(mut pending) = pending.lock() {
                        pending.remove(&job.session_id);
                    }
                    if !enabled.load(Ordering::Acquire) || !job.config.enabled {
                        continue;
                    }
                    set_active(
                        &active,
                        Some(MemoryJobStatus {
                            kind: "chat".to_string(),
                            target: job.session_id.to_string(),
                            processed: 0,
                            total: None,
                            state: "running".to_string(),
                        }),
                    );
                    emit_status(&app, &memory, &job.config, &active);
                    let result = match sessions.load(job.session_id) {
                        Ok(session) => memory.index_session(&job.config, &session).await,
                        Err(error) => Err(error),
                    };
                    match result {
                        Ok(_) => memory.clear_error(),
                        Err(error) => memory.note_error(error.to_string()),
                    }
                    set_active(&active, None);
                    emit_status(&app, &memory, &job.config, &active);
                }
            });
        }

        {
            let app = app.clone();
            let memory = memory.clone();
            let active = active.clone();
            let pending = workspace_pending.clone();
            let enabled = enabled.clone();
            tauri::async_runtime::spawn(async move {
                while let Some(job) = workspace_rx.recv().await {
                    if let Ok(mut pending) = pending.lock() {
                        pending.remove(&job.workspace);
                    }
                    if !enabled.load(Ordering::Acquire)
                        || !job.config.enabled
                        || !job.config.workspace.enabled
                    {
                        continue;
                    }
                    let target = job.workspace.to_string_lossy().to_string();
                    set_active(
                        &active,
                        Some(MemoryJobStatus {
                            kind: if job.scan { "workspace" } else { "file" }.to_string(),
                            target: target.clone(),
                            processed: 0,
                            total: None,
                            state: "running".to_string(),
                        }),
                    );
                    emit_status(&app, &memory, &job.config, &active);
                    let cancel = CancellationToken::new();
                    let result = if job.scan {
                        memory
                            .index_workspace(
                                &job.config,
                                &job.workspace,
                                &job.files,
                                &cancel,
                            )
                            .await
                    } else {
                        let mut last = Ok(Default::default());
                        for file in &job.files {
                            last = memory
                                .index_file(&job.config, &job.workspace, file)
                                .await;
                            if last.is_err() {
                                break;
                            }
                        }
                        last
                    };
                    match result {
                        Ok(_) => memory.clear_error(),
                        Err(error) => memory.note_error(error.to_string()),
                    }
                    set_active(&active, None);
                    emit_status(&app, &memory, &job.config, &active);
                }
            });
        }

        Self {
            chat_tx,
            workspace_tx,
            active,
            chat_pending,
            workspace_pending,
            enabled,
        }
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Release);
    }

    pub fn enqueue_session(&self, session_id: Uuid, config: MemoryConfig) {
        if !config.enabled {
            return;
        }
        if let Ok(mut pending) = self.chat_pending.lock() {
            if !pending.insert(session_id) {
                return;
            }
        }
        let _ = self.chat_tx.send(SessionJob { session_id, config });
    }

    pub fn enqueue_workspace(
        &self,
        workspace: PathBuf,
        config: MemoryConfig,
        extra_files: Vec<PathBuf>,
    ) {
        if !config.enabled || !config.workspace.enabled {
            return;
        }
        if let Ok(mut pending) = self.workspace_pending.lock() {
            if !pending.insert(workspace.clone()) {
                return;
            }
        }
        let _ = self.workspace_tx.send(WorkspaceJob {
            workspace,
            config,
            scan: true,
            files: extra_files,
        });
    }

    pub fn enqueue_file(&self, workspace: PathBuf, file: PathBuf, config: MemoryConfig) {
        if !config.enabled || !config.workspace.enabled {
            return;
        }
        let _ = self.workspace_tx.send(WorkspaceJob {
            workspace,
            config,
            scan: false,
            files: vec![file],
        });
    }

    pub fn enqueue_startup(
        &self,
        sessions: &SessionStore,
        config: &MemoryConfig,
        default_workspace: &Path,
    ) {
        if !config.enabled {
            return;
        }
        self.enqueue_all_sessions(sessions, config);
        if config.workspace.enabled && config.workspace.auto_index {
            self.enqueue_all_workspaces(sessions, config, default_workspace);
        }
    }

    pub fn enqueue_all_sessions(&self, sessions: &SessionStore, config: &MemoryConfig) {
        if !config.enabled {
            return;
        }
        if let Ok(list) = sessions.list() {
            for summary in list {
                self.enqueue_session(summary.id, config.clone());
            }
        }
    }

    pub fn enqueue_all_workspaces(
        &self,
        sessions: &SessionStore,
        config: &MemoryConfig,
        default_workspace: &Path,
    ) {
        if !config.enabled || !config.workspace.enabled {
            return;
        }
        let mut workspaces = HashSet::new();
        if default_workspace.is_dir() {
            workspaces.insert(default_workspace.to_path_buf());
        }
        if let Ok(list) = sessions.list() {
            for summary in list {
                if let Ok(session) = sessions.load(summary.id) {
                    let workspace = PathBuf::from(session.workspace);
                    if workspace.is_dir() {
                        workspaces.insert(workspace);
                    }
                }
            }
        }
        for workspace in workspaces {
            self.enqueue_workspace(workspace, config.clone(), Vec::new());
        }
    }

    pub fn active_job(&self) -> Option<MemoryJobStatus> {
        self.active
            .lock()
            .ok()
            .and_then(|active| active.clone())
    }

    pub fn status(&self, memory: &MemoryRuntime, config: &MemoryConfig) -> MemoryStatus {
        let mut status = memory.status(config);
        status.active_job = self.active_job();
        status
    }
}

fn set_active(active: &Arc<Mutex<Option<MemoryJobStatus>>>, status: Option<MemoryJobStatus>) {
    if let Ok(mut active) = active.lock() {
        *active = status;
    }
}

fn emit_status(
    app: &AppHandle,
    memory: &MemoryRuntime,
    config: &MemoryConfig,
    active: &Arc<Mutex<Option<MemoryJobStatus>>>,
) {
    let mut status = memory.status(config);
    status.active_job = active.lock().ok().and_then(|active| active.clone());
    events::emit_value(
        app,
        serde_json::json!({
            "type": "memory_status_changed",
            "status": status,
        }),
    );
}
