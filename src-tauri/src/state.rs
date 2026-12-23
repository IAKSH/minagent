use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, RwLock};

use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use minagent_core::memory::MemoryRuntime;
use minagent_core::{Config, SessionStore};
use minagent_proot::ProotRuntime;

use crate::mcp_manager::McpManager;
use crate::memory_indexer::MemoryIndexer;
use crate::paths::Paths;
use crate::plugin_manager::PluginManager;

/// 正在运行的会话租约表。每个会话最多一个运行，不同会话互不阻塞。
#[derive(Default)]
pub struct Runs {
    inner: Mutex<HashMap<Uuid, CancellationToken>>,
}

impl Runs {
    fn lock(&self) -> MutexGuard<'_, HashMap<Uuid, CancellationToken>> {
        self.inner.lock().unwrap_or_else(|error| error.into_inner())
    }

    pub fn any(&self) -> Option<Uuid> {
        self.lock().keys().next().copied()
    }

    pub fn active(&self) -> Vec<Uuid> {
        self.lock().keys().copied().collect()
    }

    pub fn cancel_token(&self, session_id: Uuid) -> Option<CancellationToken> {
        self.lock().get(&session_id).cloned()
    }

    pub fn try_start(&self, session_id: Uuid) -> Option<CancellationToken> {
        let mut inner = self.lock();
        if inner.contains_key(&session_id) {
            return None;
        }
        let cancel = CancellationToken::new();
        inner.insert(session_id, cancel.clone());
        Some(cancel)
    }

    pub fn finish(&self, session_id: Uuid) {
        self.lock().remove(&session_id);
    }

    /// 在会话写入期间持有注册表锁，阻止同一会话启动运行。
    pub fn lock_idle(
        &self,
        session_id: Uuid,
    ) -> Result<MutexGuard<'_, HashMap<Uuid, CancellationToken>>, Uuid> {
        let guard = self.lock();
        if guard.contains_key(&session_id) {
            Err(session_id)
        } else {
            Ok(guard)
        }
    }
}

pub struct AppState {
    pub paths: Paths,
    pub config: RwLock<Config>,
    pub sessions: SessionStore,
    #[cfg(not(target_os = "android"))]
    pub media: minagent_core::MediaServer,
    pub plugins: Arc<PluginManager>,
    pub mcp: Arc<McpManager>,
    pub proot: Arc<ProotRuntime>,
    pub runs: Runs,
    pub memory: Arc<MemoryRuntime>,
    pub memory_indexer: MemoryIndexer,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_are_independent_per_session() {
        let runs = Runs::default();
        let first = Uuid::new_v4();
        let second = Uuid::new_v4();
        let first_cancel = runs.try_start(first).expect("first session starts");
        let second_cancel = runs.try_start(second).expect("second session starts");
        assert!(runs.try_start(first).is_none());
        assert!(runs.lock_idle(first).is_err());
        assert!(runs.lock_idle(Uuid::new_v4()).is_ok());

        first_cancel.cancel();
        assert!(first_cancel.is_cancelled());
        assert!(!second_cancel.is_cancelled());

        runs.finish(first);
        assert!(runs.lock_idle(first).is_ok());
        assert_eq!(runs.active(), vec![second]);
        assert_eq!(runs.any(), Some(second));
    }
}
