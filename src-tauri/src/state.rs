use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, RwLock};

use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use minagent_core::{Config, SessionStore};
use minagent_proot::ProotRuntime;

use crate::mcp_manager::McpManager;
use crate::paths::Paths;
use crate::plugin_manager::PluginManager;

pub struct RunHandle {
    pub session_id: Uuid,
    pub cancel: CancellationToken,
    pub plugin_cancel: Arc<AtomicBool>,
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
    pub run: Mutex<Option<RunHandle>>,
}

impl AppState {
    pub fn running_session(&self) -> Option<Uuid> {
        self.run
            .lock()
            .ok()
            .and_then(|run| run.as_ref().map(|handle| handle.session_id))
    }
}
