use std::path::Path;
use std::sync::Arc;

use crate::session::SessionEnvironment;

/// A fully-resolved command line for the shell tool. Native sessions use
/// platform defaults; optional runtimes (currently Android PRoot) provide one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShellCommand {
    pub program: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub clear_env: bool,
}

/// Builds the actual command used by `run_command`.
pub trait ShellLauncher: Send + Sync {
    fn command(&self, command: &str, cwd: &Path) -> std::result::Result<ShellCommand, String>;
}

/// Resolves a session's environment into a shell launcher.
///
/// `Ok(None)` means the host shell should be used. `Err` means the session
/// explicitly requested a runtime that is not available; callers must not
/// silently fall back to the native shell in that case.
pub trait SessionRuntime: Send + Sync {
    fn shell_launcher(
        &self,
        environment: &SessionEnvironment,
        workspace: &Path,
    ) -> std::result::Result<Option<Arc<dyn ShellLauncher>>, String>;
}
