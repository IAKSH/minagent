use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use base64::Engine as _;

use serde::Serialize;
use serde_json::{json, Value};
use tauri::{AppHandle, Manager, State};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use minagent_core::agent::{Agent, RunOutcome, TurnInput, TurnSink};
use minagent_core::attachment::{Attachment, MAX_ATTACHMENTS_PER_MESSAGE, MAX_ATTACHMENT_BYTES};
use minagent_core::config::{validate_mcp_server, Config, McpServerConfig, WebConfig};
use minagent_core::llm::openai::OpenAiClient;
use minagent_core::memory::{MemoryConfig, MemoryRuntime, MemoryStatus};
use minagent_core::model::{model_change_notice, ModelSelection, ReasoningEffort};
use minagent_core::runtime::SessionRuntime;
use minagent_core::session::{ReaderDocument, Session, SessionEnvironment, SessionView};
use minagent_core::skills::{SkillInfo, SkillStore};
use minagent_core::tools::{Tool, ToolRegistry};
use minagent_core::{Error as CoreError, SessionStore};
use minagent_proot::ProotEnvironmentInfo;

use crate::events;
use crate::mcp_manager::{McpManager, McpServerInfo};
use crate::paths::Paths;
use crate::plugin_manager::{PluginInfo, PluginManager, PluginUiState};
use crate::state::AppState;

#[derive(Debug, Serialize)]
pub struct ApiError {
    pub code: String,
    pub message: String,
}

impl ApiError {
    fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            message: message.into(),
        }
    }

    fn busy(session_id: Uuid) -> Self {
        Self::new(
            "busy",
            format!("会话 {session_id} 正在运行，请等待或先停止"),
        )
    }
}

type ApiResult<T> = std::result::Result<T, ApiError>;

impl From<CoreError> for ApiError {
    fn from(error: CoreError) -> Self {
        let code = match &error {
            CoreError::Config(_) => "config",
            CoreError::Canceled => "canceled",
            CoreError::NotFound(_) => "not_found",
            CoreError::Session(_) => "session",
            CoreError::Tool(_) => "tool",
            CoreError::Context(_) => "context",
            CoreError::Media(_) => "media",
            CoreError::Memory(_) => "memory",
            _ => "core",
        };
        Self::new(code, error.to_string())
    }
}

impl From<std::io::Error> for ApiError {
    fn from(error: std::io::Error) -> Self {
        Self::new("io", error.to_string())
    }
}

#[derive(Serialize)]
pub struct AppInfo {
    version: String,
    platform: String,
    arch: String,
    config_dir: String,
    data_dir: String,
    workspace: String,
    skills_dir: String,
    plugins_dir: String,
}

#[derive(Serialize)]
pub struct ProotStatus {
    supported: bool,
    reason: Option<String>,
    environments: Vec<ProotEnvironmentInfo>,
}

#[derive(Serialize)]
pub struct RunStatus {
    sessions: Vec<String>,
}

fn parse_uuid(value: &str) -> ApiResult<Uuid> {
    Uuid::parse_str(value).map_err(|_| ApiError::new("bad_request", "非法会话 ID"))
}

fn config_of(state: &AppState) -> Config {
    state
        .config
        .read()
        .map(|config| config.clone())
        .unwrap_or_default()
}

pub(crate) fn ensure_idle(state: &AppState) -> ApiResult<()> {
    if let Some(session_id) = state.runs.any() {
        return Err(ApiError::busy(session_id));
    }
    Ok(())
}

fn workspace_for(config: &Config, paths: &Paths) -> String {
    config
        .workspace
        .as_deref()
        .filter(|workspace| !workspace.trim().is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| app_default_workspace(paths).display().to_string())
}

fn app_default_workspace(paths: &Paths) -> PathBuf {
    paths.data_dir.join("workspace")
}

fn clean_path_string(path: &Path) -> String {
    let text = path.display().to_string();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        text
    }
}

fn validate_workspace_path(path: &Path, create: bool, data_dir: &Path) -> ApiResult<String> {
    if path.as_os_str().is_empty() {
        return Err(ApiError::new("workspace", "工作区路径不能为空"));
    }
    if !path.is_absolute() {
        return Err(ApiError::new("workspace", "工作区必须使用绝对路径"));
    }
    if cfg!(target_os = "android") {
        if path
            .components()
            .any(|component| matches!(component, Component::ParentDir))
        {
            return Err(ApiError::new("workspace", "Android 工作区路径不能包含 .."));
        }
        if !path.exists() && !path.starts_with(data_dir) {
            return Err(ApiError::new(
                "workspace",
                "Android 只支持应用私有目录内的工作区",
            ));
        }
    }
    if !path.exists() {
        if !create {
            return Err(ApiError::new(
                "workspace",
                format!("工作区不存在: {}", path.display()),
            ));
        }
        fs::create_dir_all(path).map_err(|error| {
            ApiError::new(
                "workspace",
                format!("无法创建工作区 {}: {error}", path.display()),
            )
        })?;
    }
    let canonical = fs::canonicalize(path).map_err(|error| {
        ApiError::new(
            "workspace",
            format!("无法解析工作区 {}: {error}", path.display()),
        )
    })?;
    if cfg!(target_os = "android") {
        let data = fs::canonicalize(data_dir).map_err(|error| {
            ApiError::new("workspace", format!("无法解析应用数据目录: {error}"))
        })?;
        if !canonical.starts_with(&data) {
            return Err(ApiError::new(
                "workspace",
                "Android 只支持应用私有目录内的工作区",
            ));
        }
    }
    let metadata = fs::metadata(&canonical).map_err(|error| {
        ApiError::new(
            "workspace",
            format!("无法读取工作区 {}: {error}", canonical.display()),
        )
    })?;
    if !metadata.is_dir() {
        return Err(ApiError::new(
            "workspace",
            format!("工作区不是目录: {}", canonical.display()),
        ));
    }
    Ok(clean_path_string(&canonical))
}

fn resolve_workspace(
    state: &AppState,
    requested: Option<&str>,
    create_explicit: bool,
) -> ApiResult<String> {
    match requested.map(str::trim).filter(|value| !value.is_empty()) {
        Some(path) => {
            validate_workspace_path(Path::new(path), create_explicit, &state.paths.data_dir)
        }
        None => {
            let default = workspace_for(&config_of(state), &state.paths);
            validate_workspace_path(Path::new(&default), true, &state.paths.data_dir)
        }
    }
}

fn proot_platform_supported() -> bool {
    cfg!(all(target_os = "android", target_arch = "aarch64"))
}

fn validate_session_environment(
    state: &AppState,
    environment: &SessionEnvironment,
) -> ApiResult<()> {
    match environment {
        SessionEnvironment::Native => Ok(()),
        SessionEnvironment::Proot { id } => {
            if !proot_platform_supported() {
                return Err(ApiError::new(
                    "environment",
                    "当前平台或设备架构不支持 PRoot 环境",
                ));
            }
            if !state.proot.libraries_ready() {
                return Err(ApiError::new(
                    "environment",
                    "当前 APK 未包含 PRoot 运行时，请使用 scripts/android-build.sh 重新构建",
                ));
            }
            if !state.proot.is_installed(id) {
                return Err(ApiError::new(
                    "environment",
                    format!("PRoot 环境 `{id}` 尚未安装，请先在设置中安装"),
                ));
            }
            Ok(())
        }
    }
}

fn proot_status_inner(state: &AppState) -> ProotStatus {
    let platform = proot_platform_supported();
    let libraries = platform && state.proot.libraries_ready();
    let reason = if !platform {
        Some("PRoot 仅支持 Android arm64".to_string())
    } else if !libraries {
        Some("当前 APK 未包含 PRoot 运行时".to_string())
    } else {
        None
    };
    ProotStatus {
        supported: libraries,
        reason,
        environments: if libraries {
            state.proot.list()
        } else {
            Vec::new()
        },
    }
}

fn ensure_proot_supported(state: &AppState) -> ApiResult<()> {
    if !proot_platform_supported() {
        return Err(ApiError::new(
            "environment",
            "当前平台或设备架构不支持 PRoot 环境",
        ));
    }
    if !state.proot.libraries_ready() {
        return Err(ApiError::new(
            "environment",
            "当前 APK 未包含 PRoot 运行时，请使用 scripts/android-build.sh 重新构建",
        ));
    }
    Ok(())
}

fn build_skills(paths: &Paths, config: &Config, plugins: &PluginManager) -> ApiResult<SkillStore> {
    SkillStore::load(
        &paths.skills_dir,
        &config.skills_disabled,
        plugins.skill_files(),
    )
    .map_err(ApiError::from)
}

fn make_agent(
    config: Config,
    model: minagent_core::model::ResolvedModel,
    skills: &SkillStore,
    tools: Vec<Arc<dyn Tool>>,
    runtime: Option<Arc<dyn SessionRuntime>>,
    memory: Arc<MemoryRuntime>,
) -> ApiResult<Agent> {
    let client = OpenAiClient::new(&model.base_url)?.with_api_key(model.api_key.clone());
    let mut agent = Agent::new(
        config,
        model,
        Arc::new(client),
        ToolRegistry::new(tools),
        skills.enabled(),
    )
    .with_memory(memory);
    if let Some(runtime) = runtime {
        agent = agent.with_runtime(runtime);
    }
    Ok(agent)
}

fn combined_tools(
    config: &Config,
    skills: &SkillStore,
    plugins: &PluginManager,
    mcp: &McpManager,
    memory: &Arc<MemoryRuntime>,
) -> Vec<Arc<dyn Tool>> {
    let mut tools = ToolRegistry::default_tools(config, &skills.enabled());
    tools.extend(plugins.tools());
    tools.extend(mcp.tools());
    tools.extend(minagent_core::memory::memory_tools(
        memory.clone(),
        &config.memory,
    ));
    tools
}

fn view_for(
    config: &Config,
    skills: &SkillStore,
    plugins: &PluginManager,
    mcp: &McpManager,
    memory: &Arc<MemoryRuntime>,
    session: &Session,
) -> ApiResult<SessionView> {
    let model_view = config.model_view(session.model_selection.as_ref());
    let Some(selection) = session.model_selection.as_ref() else {
        return Ok(session.view(None, model_view));
    };
    let Ok(model) = config.resolve_model(selection) else {
        return Ok(session.view(None, model_view));
    };
    let tools = combined_tools(config, skills, plugins, mcp, memory);
    let agent = make_agent(config.clone(), model, skills, tools, None, memory.clone())?;
    Ok(agent.session_view(session))
}

/// 一次运行在注册表中的租约；Drop 时移除，保证错误/取消/提前返回都清理。
struct RunSlot {
    app: AppHandle,
    session_id: Uuid,
    cancel: CancellationToken,
}

impl Drop for RunSlot {
    fn drop(&mut self) {
        self.app.state::<AppState>().runs.finish(self.session_id);
    }
}

enum RunInput {
    Turn(TurnInput),
    Compact,
}

fn begin_run(app: &AppHandle, session_id: Uuid) -> ApiResult<RunSlot> {
    let state = app.state::<AppState>();
    let Some(cancel) = state.runs.try_start(session_id) else {
        return Err(ApiError::busy(session_id));
    };
    if let Err(error) = state.sessions.load(session_id) {
        state.runs.finish(session_id);
        return Err(error.into());
    }
    Ok(RunSlot {
        app: app.clone(),
        session_id,
        cancel,
    })
}

struct PreparedRun {
    config: Config,
    model: minagent_core::model::ResolvedModel,
    sessions: SessionStore,
    skills: SkillStore,
    tools: Vec<Arc<dyn Tool>>,
    runtime: Arc<dyn SessionRuntime>,
    memory: Arc<MemoryRuntime>,
}

fn prepare_run(app: &AppHandle, session: &Session) -> ApiResult<PreparedRun> {
    let state = app.state::<AppState>();
    let config = config_of(&state);
    let Some(selection) = session.model_selection.as_ref() else {
        return Err(ApiError::new(
            "model",
            "当前会话尚未选择模型，请在输入框左下角选择模型",
        ));
    };
    let model = config.validate_for_request(selection)?;
    let skills = build_skills(&state.paths, &config, &state.plugins)?;
    let memory = state.memory.clone();
    let tools = combined_tools(&config, &skills, &state.plugins, &state.mcp, &memory);
    let runtime: Arc<dyn SessionRuntime> = state.proot.clone();
    Ok(PreparedRun {
        config,
        model,
        sessions: state.sessions.clone(),
        skills,
        tools,
        runtime,
        memory,
    })
}

async fn execute_run(
    app: &AppHandle,
    session_id: Uuid,
    input: RunInput,
    cancel: CancellationToken,
) -> ApiResult<RunOutcome> {
    let sessions = app.state::<AppState>().sessions.clone();
    let mut session = sessions.load(session_id)?;
    let PreparedRun {
        config,
        model,
        sessions,
        skills,
        tools,
        runtime,
        memory,
    } = prepare_run(app, &session)?;
    let agent = make_agent(config, model, &skills, tools, Some(runtime), memory)?;
    let mut sink = {
        let app_emit = app.clone();
        let save_sessions = sessions.clone();
        TurnSink::new(
            move |event| events::emit_session(&app_emit, session_id, &event),
            move |session| {
                let _ = save_sessions.save(session);
            },
        )
    };
    let (outcome, compacted) = match input {
        RunInput::Turn(input) => (
            agent
                .run_turn(&mut session, input, &mut sink, cancel)
                .await?,
            false,
        ),
        RunInput::Compact => {
            agent.compact(&mut session, true, &mut sink, cancel).await?;
            (RunOutcome::default(), true)
        }
    };
    sessions.save(&session)?;
    if compacted {
        events::emit_session(
            app,
            session_id,
            &json!({ "type": "turn_finished", "session": agent.session_view(&session) }),
        );
    }
    Ok(outcome)
}

fn spawn_run(
    app: AppHandle,
    session_id: Uuid,
    input: RunInput,
    slot: RunSlot,
) {
    tauri::async_runtime::spawn(async move {
        let cancel = slot.cancel.clone();
        let result = execute_run(&app, session_id, input, cancel).await;
        {
            let state = app.state::<AppState>();
            let config = config_of(&state);
            if config.memory.enabled {
                state
                    .memory_indexer
                    .enqueue_session(session_id, config.memory.clone());
            }
        }
        // 先释放运行租约，再通知前端结束，避免紧接着发送新消息时命中 busy。
        drop(slot);
        let (ok, canceled, error) = match result {
            Ok(outcome) => (!outcome.canceled, outcome.canceled, None),
            Err(error) if error.code == "canceled" => (false, true, None),
            Err(error) => (false, false, Some(error.message)),
        };
        events::emit_session(
            &app,
            session_id,
            &json!({
                "type": "run_finished",
                "ok": ok,
                "canceled": canceled,
                "error": error,
            }),
        );
    });
}

#[tauri::command]
pub fn get_config(state: State<'_, AppState>) -> Config {
    config_of(&state)
}

#[tauri::command]
pub fn default_system_prompt(state: State<'_, AppState>) -> ApiResult<String> {
    let config = config_of(&state);
    let skills = build_skills(&state.paths, &config, &state.plugins)?;
    let catalog = skills
        .skills()
        .iter()
        .filter(|skill| skill.enabled)
        .map(|skill| format!("- {}: {}", skill.name, skill.description))
        .collect::<Vec<_>>()
        .join("\n");
    let workspace = workspace_for(&config, &state.paths);
    Ok(minagent_core::agent::prompt::build_default_system_prompt(
        &config,
        &workspace,
        &SessionEnvironment::Native,
        &catalog,
    ))
}

#[tauri::command]
pub fn save_config(state: State<'_, AppState>, mut config: Config) -> ApiResult<Config> {
    let old_memory = state.config.read().ok().map(|current| current.memory.clone());
    config.normalize();
    config.validate_web().map_err(ApiError::from)?;
    config.validate_memory().map_err(ApiError::from)?;
    config.validate().map_err(ApiError::from)?;
    if let Some(workspace) = config.workspace.clone() {
        config.workspace = Some(validate_workspace_path(
            Path::new(&workspace),
            true,
            &state.paths.data_dir,
        )?);
    }
    config.save(&state.paths.config_file)?;
    if let Ok(mut current) = state.config.write() {
        *current = config.clone();
    }
    state.memory_indexer.set_enabled(config.memory.enabled);
    let endpoint_compatible = old_memory
        .as_ref()
        .map(|old| !old.enabled || old.same_embedding_endpoint(&config.memory))
        .unwrap_or(true);
    if config.memory.enabled && endpoint_compatible {
        state.memory_indexer.enqueue_startup(
            &state.sessions,
            &config.memory,
            Path::new(&workspace_for(&config, &state.paths)),
        );
    }
    Ok(config)
}

#[tauri::command]
pub async fn list_provider_models(
    base_url: String,
    api_key: Option<String>,
) -> ApiResult<Vec<String>> {
    let base_url = base_url.trim().trim_end_matches('/').to_string();
    if !base_url.starts_with("http://") && !base_url.starts_with("https://") {
        return Err(ApiError::new(
            "config",
            "Base URL 必须以 http:// 或 https:// 开头",
        ));
    }
    let key = api_key.unwrap_or_default();
    let key = if key.trim().is_empty() {
        std::env::var("OPENAI_API_KEY").unwrap_or_default()
    } else {
        key
    };
    let client = OpenAiClient::new(&base_url)?.with_api_key(key);
    client.list_models().await.map_err(ApiError::from)
}

#[tauri::command]
pub async fn test_web_search(mut config: WebConfig, query: String) -> ApiResult<String> {
    config.normalize();
    config.validate().map_err(ApiError::from)?;
    let query = query.trim().to_string();
    if query.is_empty() {
        return Err(ApiError::new("bad_request", "请输入搜索词"));
    }
    let count = config.max_results;
    minagent_core::tools::web::execute_search(&config, &query, count)
        .await
        .map_err(|error| ApiError::new("web_search", error))
}

#[tauri::command]
pub fn get_memory_status(state: State<'_, AppState>) -> ApiResult<MemoryStatus> {
    let config = config_of(&state);
    Ok(state.memory_indexer.status(&state.memory, &config.memory))
}

#[tauri::command]
pub async fn test_memory_embedding(mut config: MemoryConfig) -> ApiResult<usize> {
    config.normalize();
    let client = minagent_core::memory::embed::EmbeddingClient::new(&config.embedding)
        .map_err(ApiError::from)?;
    let vectors = client
        .embed(&["MinAgent embedding test".to_string()])
        .await
        .map_err(ApiError::from)?;
    let dimension = vectors.first().map(Vec::len).unwrap_or(0);
    if dimension == 0 {
        return Err(ApiError::new("memory", "embedding 返回了空向量"));
    }
    Ok(dimension)
}

#[tauri::command]
pub fn index_memory_workspace(
    state: State<'_, AppState>,
    workspace: Option<String>,
) -> ApiResult<()> {
    let config = config_of(&state);
    if !config.memory.enabled || !config.memory.workspace.enabled {
        return Err(ApiError::new("memory", "记忆与检索或工作区索引未启用"));
    }
    let workspace = resolve_workspace(&state, workspace.as_deref(), true)?;
    state.memory_indexer.enqueue_workspace(
        PathBuf::from(workspace),
        config.memory.clone(),
        Vec::new(),
    );
    Ok(())
}

#[tauri::command]
pub fn rebuild_memory_index(
    state: State<'_, AppState>,
    scope: String,
    workspace: Option<String>,
) -> ApiResult<()> {
    let config = config_of(&state);
    if !config.memory.enabled {
        return Err(ApiError::new("memory", "记忆与检索未启用"));
    }
    let default_workspace = workspace_for(&config, &state.paths);
    match scope.as_str() {
        "chat" => {
            state.memory.clear_chat().map_err(ApiError::from)?;
            state
                .memory_indexer
                .enqueue_all_sessions(&state.sessions, &config.memory);
        }
        "workspace" => {
            if let Some(workspace) = workspace {
                let workspace = resolve_workspace(&state, Some(&workspace), false)?;
                state
                    .memory
                    .clear_workspace(&workspace)
                    .map_err(ApiError::from)?;
                state.memory_indexer.enqueue_workspace(
                    PathBuf::from(workspace),
                    config.memory.clone(),
                    Vec::new(),
                );
            } else {
                state
                    .memory
                    .clear_all_workspaces()
                    .map_err(ApiError::from)?;
                state.memory_indexer.enqueue_all_workspaces(
                    &state.sessions,
                    &config.memory,
                    Path::new(&default_workspace),
                );
            }
        }
        "all" => {
            state.memory.clear_chat().map_err(ApiError::from)?;
            state
                .memory
                .clear_all_workspaces()
                .map_err(ApiError::from)?;
            state
                .memory_indexer
                .enqueue_all_sessions(&state.sessions, &config.memory);
            state.memory_indexer.enqueue_all_workspaces(
                &state.sessions,
                &config.memory,
                Path::new(&default_workspace),
            );
        }
        _ => return Err(ApiError::new("bad_request", "未知的记忆索引范围")),
    }
    Ok(())
}

#[tauri::command]
pub fn clear_memory_index(
    state: State<'_, AppState>,
    scope: String,
    workspace: Option<String>,
) -> ApiResult<()> {
    match scope.as_str() {
        "chat" => state.memory.clear_chat().map_err(ApiError::from)?,
        "workspace" => {
            if let Some(workspace) = workspace {
                let workspace = resolve_workspace(&state, Some(&workspace), false)?;
                state
                    .memory
                    .clear_workspace(&workspace)
                    .map_err(ApiError::from)?;
            } else {
                state
                    .memory
                    .clear_all_workspaces()
                    .map_err(ApiError::from)?;
            }
        }
        "all" => {
            state.memory.clear_chat().map_err(ApiError::from)?;
            state
                .memory
                .clear_all_workspaces()
                .map_err(ApiError::from)?;
        }
        _ => return Err(ApiError::new("bad_request", "未知的记忆索引范围")),
    }
    Ok(())
}

#[tauri::command]
pub fn app_info(app: AppHandle, state: State<'_, AppState>) -> AppInfo {
    let config = config_of(&state);
    AppInfo {
        version: app.package_info().version.to_string(),
        platform: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        config_dir: state.paths.config_dir.display().to_string(),
        data_dir: state.paths.data_dir.display().to_string(),
        workspace: workspace_for(&config, &state.paths),
        skills_dir: state.paths.skills_dir.display().to_string(),
        plugins_dir: state.paths.plugins_dir.display().to_string(),
    }
}

#[tauri::command]
pub fn set_android_native_lib_dir(state: State<'_, AppState>, path: String) -> ApiResult<()> {
    #[cfg(target_os = "android")]
    {
        if proot_platform_supported() {
            let dir = PathBuf::from(path);
            if !dir.is_dir() {
                return Err(ApiError::new("environment", "Android 原生库目录不存在"));
            }
            state.proot.set_native_lib_dir(dir);
        }
    }
    #[cfg(not(target_os = "android"))]
    let _ = (state, path);
    Ok(())
}

#[tauri::command]
pub fn proot_status(state: State<'_, AppState>) -> ProotStatus {
    proot_status_inner(&state)
}

#[tauri::command]
pub async fn install_proot_environment(
    state: State<'_, AppState>,
    id: String,
) -> ApiResult<ProotStatus> {
    ensure_idle(&state)?;
    ensure_proot_supported(&state)?;
    state
        .proot
        .install(&id)
        .await
        .map_err(|error| ApiError::new("proot", error.to_string()))?;
    Ok(proot_status_inner(&state))
}

#[tauri::command]
pub async fn remove_proot_environment(
    state: State<'_, AppState>,
    id: String,
) -> ApiResult<ProotStatus> {
    ensure_idle(&state)?;
    ensure_proot_supported(&state)?;
    let references = state
        .sessions
        .environment_references(&id)
        .map_err(ApiError::from)?;
    if references > 0 {
        return Err(ApiError::new(
            "in_use",
            format!("仍有 {references} 个会话使用该环境，不能删除"),
        ));
    }
    state
        .proot
        .remove(&id)
        .await
        .map_err(|error| ApiError::new("proot", error.to_string()))?;
    Ok(proot_status_inner(&state))
}

/// 把对话里引用的图片/视频/音频解析成本机文件，返回 WebView 可直接加载的 URL：
/// 桌面端走 loopback 媒体服务（支持 Range），Android 走 asset 协议（release 包
/// 禁止 cleartext HTTP）。解析规则（相对工作区、`~`、`file://`、扩展名白名单）
/// 在 `minagent_core::media` 里实现，前端只负责展示。
#[tauri::command]
pub fn resolve_media_path(
    _app: AppHandle,
    _state: State<'_, AppState>,
    path: String,
    session_id: Option<String>,
) -> ApiResult<Option<String>> {
    let state: &AppState = &_state;
    let config = config_of(state);
    let workspace = match session_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
    {
        Some(id) => state.sessions.load(parse_uuid(id)?)?.workspace,
        None => workspace_for(&config, &state.paths),
    };
    let Some(resolved) =
        minagent_core::media::resolve_media_path(std::path::Path::new(&workspace), &path)
    else {
        return Ok(None);
    };

    #[cfg(target_os = "android")]
    let url = register_android_asset(&_app, &resolved)?;
    #[cfg(not(target_os = "android"))]
    let url = register_loopback_media(state, &resolved)?;
    Ok(Some(url))
}

/// 桌面端：登记到 loopback 媒体服务（支持 Range，视频可拖动）。
#[cfg(not(target_os = "android"))]
fn register_loopback_media(state: &AppState, path: &std::path::Path) -> ApiResult<String> {
    state.media.register(path).map_err(ApiError::from)
}

/// Android：release WebView 禁止 cleartext HTTP（loopback 也一样），改用 Tauri 的
/// asset 协议；编码方式与前端 `convertFileSrc` 保持一致。
#[cfg(target_os = "android")]
fn register_android_asset(app: &AppHandle, path: &std::path::Path) -> ApiResult<String> {
    app.asset_protocol_scope()
        .allow_file(path)
        .map_err(|error| ApiError::new("media", format!("无法开放媒体文件: {error}")))?;
    use std::fmt::Write as _;
    let mut encoded = String::with_capacity(path.as_os_str().len() * 3);
    for byte in path.to_string_lossy().as_bytes() {
        match byte {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'!'
            | b'~'
            | b'*'
            | b'\''
            | b'('
            | b')' => encoded.push(*byte as char),
            _ => {
                let _ = write!(encoded, "%{byte:02X}");
            }
        }
    }
    Ok(format!("http://asset.localhost/{encoded}"))
}

#[tauri::command]
pub fn list_sessions(state: State<'_, AppState>) -> ApiResult<Vec<minagent_core::SessionSummary>> {
    state.sessions.list().map_err(ApiError::from)
}

#[tauri::command]
pub fn get_session(state: State<'_, AppState>, session_id: String) -> ApiResult<SessionView> {
    let id = parse_uuid(&session_id)?;
    let config = config_of(&state);
    let skills = build_skills(&state.paths, &config, &state.plugins)?;
    let session = state.sessions.load(id)?;
    if config.memory.enabled
        && config.memory.workspace.enabled
        && config.memory.workspace.auto_index
    {
        state.memory_indexer.enqueue_workspace(
            PathBuf::from(&session.workspace),
            config.memory.clone(),
            Vec::new(),
        );
    }
    view_for(
        &config,
        &skills,
        &state.plugins,
        &state.mcp,
        &state.memory,
        &session,
    )
}

#[tauri::command]
pub fn new_session(
    state: State<'_, AppState>,
    workspace: Option<String>,
    environment: Option<SessionEnvironment>,
) -> ApiResult<SessionView> {
    let config = config_of(&state);
    let environment = environment.unwrap_or_default();
    validate_session_environment(&state, &environment)?;
    let workspace = resolve_workspace(&state, workspace.as_deref(), true)?;
    let mut session = Session::new(workspace).with_environment(environment);
    session.model_state_initialized = true;
    session.model_selection = config.default_selection();
    if config.agent.notify_model_changes {
        if let Some(selection) = session.model_selection.as_ref() {
            let model = config.model_view(Some(selection));
            if let Some(notice) = model_change_notice(None, &model) {
                session.append_system(notice);
            }
        }
    }
    state.sessions.save(&session)?;
    if config.memory.enabled
        && config.memory.workspace.enabled
        && config.memory.workspace.auto_index
    {
        state.memory_indexer.enqueue_workspace(
            PathBuf::from(&session.workspace),
            config.memory.clone(),
            Vec::new(),
        );
    }
    let skills = build_skills(&state.paths, &config, &state.plugins)?;
    view_for(
        &config,
        &skills,
        &state.plugins,
        &state.mcp,
        &state.memory,
        &session,
    )
}

#[tauri::command]
pub fn update_session_setup(
    state: State<'_, AppState>,
    session_id: String,
    workspace: Option<String>,
    environment: SessionEnvironment,
) -> ApiResult<SessionView> {
    let id = parse_uuid(&session_id)?;
    validate_session_environment(&state, &environment)?;
    let workspace = resolve_workspace(&state, workspace.as_deref(), true)?;
    let runs = state
        .runs
        .lock_idle(id)
        .map_err(|_| ApiError::busy(id))?;
    let mut session = state.sessions.load(id)?;
    if session
        .messages
        .iter()
        .any(|message| message.role != minagent_core::session::Role::System)
    {
        return Err(ApiError::new(
            "session",
            "会话已经开始，不能修改工作区或运行环境",
        ));
    }
    session.workspace = workspace;
    session.environment = environment;
    session.touch();
    state.sessions.save(&session)?;
    drop(runs);
    let config = config_of(&state);
    if config.memory.enabled
        && config.memory.workspace.enabled
        && config.memory.workspace.auto_index
    {
        state.memory_indexer.enqueue_workspace(
            PathBuf::from(&session.workspace),
            config.memory.clone(),
            Vec::new(),
        );
    }
    let skills = build_skills(&state.paths, &config, &state.plugins)?;
    view_for(
        &config,
        &skills,
        &state.plugins,
        &state.mcp,
        &state.memory,
        &session,
    )
}

fn view_session(state: &AppState, config: &Config, session: &Session) -> ApiResult<SessionView> {
    let skills = build_skills(&state.paths, config, &state.plugins)?;
    view_for(
        config,
        &skills,
        &state.plugins,
        &state.mcp,
        &state.memory,
        session,
    )
}

#[tauri::command]
pub fn set_session_model(
    app: AppHandle,
    session_id: String,
    provider_id: String,
    model_id: String,
) -> ApiResult<SessionView> {
    let id = parse_uuid(&session_id)?;
    let state = app.state::<AppState>();
    let _guard = state
        .runs
        .lock_idle(id)
        .map_err(|_| ApiError::busy(id))?;
    let config = config_of(&state);
    let (_, model) = config
        .find_provider_model(&provider_id, &model_id)
        .ok_or_else(|| ApiError::new("model", "所选模型已不存在，请重新选择"))?;
    let selection = ModelSelection {
        provider_id,
        model_id,
        reasoning_effort: model.reasoning_effort,
    };
    let mut session = state.sessions.load(id)?;
    minagent_core::model::apply_session_model_selection(&config, &mut session, selection);
    state.sessions.save(&session)?;
    view_session(&state, &config, &session)
}

#[tauri::command]
pub fn set_session_reasoning(
    app: AppHandle,
    session_id: String,
    reasoning_effort: Option<ReasoningEffort>,
) -> ApiResult<SessionView> {
    let id = parse_uuid(&session_id)?;
    let state = app.state::<AppState>();
    let _guard = state
        .runs
        .lock_idle(id)
        .map_err(|_| ApiError::busy(id))?;
    let config = config_of(&state);
    let mut session = state.sessions.load(id)?;
    let Some(current) = session.model_selection.clone() else {
        return Err(ApiError::new(
            "model",
            "当前会话尚未选择模型，请先选择模型",
        ));
    };
    if config
        .find_provider_model(&current.provider_id, &current.model_id)
        .is_none()
    {
        return Err(ApiError::new(
            "model",
            "当前选择的模型已不可用，请先重新选择模型",
        ));
    }
    let selection = ModelSelection {
        reasoning_effort,
        ..current
    };
    minagent_core::model::apply_session_model_selection(&config, &mut session, selection);
    state.sessions.save(&session)?;
    view_session(&state, &config, &session)
}

#[tauri::command]
pub fn rename_session(
    state: State<'_, AppState>,
    session_id: String,
    title: String,
) -> ApiResult<()> {
    let id = parse_uuid(&session_id)?;
    let _runs = state
        .runs
        .lock_idle(id)
        .map_err(|_| ApiError::busy(id))?;
    let mut session = state.sessions.load(id)?;
    let title = title.trim();
    session.title = if title.is_empty() {
        "新会话".to_string()
    } else {
        title.chars().take(80).collect()
    };
    session.touch();
    state.sessions.save(&session).map_err(ApiError::from)?;
    let _ = state.memory.update_session_title(id, &session.title);
    Ok(())
}

#[tauri::command]
pub fn delete_session(state: State<'_, AppState>, session_id: String) -> ApiResult<()> {
    let id = parse_uuid(&session_id)?;
    let _runs = state
        .runs
        .lock_idle(id)
        .map_err(|_| ApiError::busy(id))?;
    state.sessions.delete(id).map_err(ApiError::from)?;
    let _ = state.memory.delete_session(id);
    Ok(())
}

#[tauri::command]
pub fn get_status(state: State<'_, AppState>) -> RunStatus {
    let sessions = state.runs.active().into_iter().map(|id| id.to_string()).collect();
    RunStatus { sessions }
}

/// 保存用户上传的附件（base64 传输），返回保存后的路径与元数据。
#[tauri::command]
pub async fn save_attachment(
    state: State<'_, AppState>,
    session_id: String,
    name: String,
    mime: Option<String>,
    data: String,
) -> ApiResult<Attachment> {
    let id = parse_uuid(&session_id)?;
    let session = state.sessions.load(id)?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data.as_bytes())
        .map_err(|error| {
            ApiError::new("bad_request", format!("附件数据不是合法的 base64：{error}"))
        })?;
    if bytes.len() > MAX_ATTACHMENT_BYTES {
        return Err(ApiError::new(
            "bad_request",
            format!(
                "附件过大（{} 字节，上限 {} 字节）",
                bytes.len(),
                MAX_ATTACHMENT_BYTES
            ),
        ));
    }
    minagent_core::attachment::save_attachment(
        std::path::Path::new(&session.workspace),
        id,
        &name,
        mime.as_deref(),
        &bytes,
    )
    .map_err(ApiError::from)
}

fn validate_session_model(state: &AppState, id: Uuid) -> ApiResult<()> {
    let config = config_of(state);
    let session = state.sessions.load(id)?;
    let Some(selection) = session.model_selection.as_ref() else {
        return Err(ApiError::new(
            "model",
            "当前会话尚未选择模型，请在输入框左下角选择模型",
        ));
    };
    config.validate_for_request(selection)?;
    Ok(())
}

#[tauri::command]
pub async fn send_message(
    app: AppHandle,
    session_id: String,
    text: String,
    attachments: Option<Vec<Attachment>>,
    reader_document: Option<ReaderDocument>,
) -> ApiResult<()> {
    let id = parse_uuid(&session_id)?;
    let attachments = attachments.unwrap_or_default();
    if attachments.len() > MAX_ATTACHMENTS_PER_MESSAGE {
        return Err(ApiError::new(
            "bad_request",
            format!("附件数量过多（上限 {MAX_ATTACHMENTS_PER_MESSAGE} 个）"),
        ));
    }
    if text.trim().is_empty() && attachments.is_empty() {
        return Err(ApiError::new("bad_request", "消息不能为空"));
    }
    for attachment in &attachments {
        if !std::path::Path::new(&attachment.path).is_file() {
            return Err(ApiError::new(
                "bad_request",
                format!("附件不存在：{}", attachment.name),
            ));
        }
    }
    {
        let state = app.state::<AppState>();
        validate_session_model(&state, id)?;
    }
    {
        let state = app.state::<AppState>();
        let config = config_of(&state);
        if config.memory.enabled {
            if let Ok(session) = state.sessions.load(id) {
                let workspace = PathBuf::from(&session.workspace);
                if config.memory.workspace.enabled && config.memory.workspace.auto_index {
                    state.memory_indexer.enqueue_workspace(
                        workspace.clone(),
                        config.memory.clone(),
                        Vec::new(),
                    );
                }
                if let Some(path) = reader_document
                    .as_ref()
                    .and_then(|document| document.path.as_deref())
                    .map(PathBuf::from)
                    .filter(|path| path.is_file())
                {
                    state
                        .memory_indexer
                        .enqueue_file(workspace, path, config.memory.clone());
                }
            }
        }
    }
    let mut input = TurnInput::message_with_attachments(text, attachments);
    if let Some(document) = reader_document {
        input = input.with_system_notice(document.notice());
    }
    let slot = begin_run(&app, id)?;
    spawn_run(app, id, RunInput::Turn(input), slot);
    Ok(())
}

const MAX_READER_PDF_BYTES: u64 = 128 * 1024 * 1024;

/// 桌面端通过系统文件对话框取得 PDF 路径后，读取原始字节交给 PDF.js。
/// 仅接受 PDF 扩展名并限制大小，返回 ArrayBuffer（不经过 JSON/base64）。
#[tauri::command]
pub async fn read_pdf_file(path: String) -> ApiResult<tauri::ipc::Response> {
    let file_path = PathBuf::from(&path);
    let is_pdf = file_path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("pdf"));
    if !is_pdf {
        return Err(ApiError::new("bad_request", "只能打开 PDF 文件"));
    }
    let metadata = tokio::fs::metadata(&file_path)
        .await
        .map_err(|error| ApiError::new("io", format!("无法读取 PDF 文件：{error}")))?;
    if !metadata.is_file() {
        return Err(ApiError::new("bad_request", "所选路径不是文件"));
    }
    if metadata.len() > MAX_READER_PDF_BYTES {
        return Err(ApiError::new(
            "bad_request",
            "PDF 超过 128 MB，当前阅读器无法一次载入这么大的文件。",
        ));
    }
    let bytes = tokio::fs::read(&file_path)
        .await
        .map_err(|error| ApiError::new("io", format!("无法读取 PDF 文件：{error}")))?;
    Ok(tauri::ipc::Response::new(bytes))
}

#[tauri::command]
pub async fn retry_turn(app: AppHandle, session_id: String) -> ApiResult<()> {
    let id = parse_uuid(&session_id)?;
    {
        let state = app.state::<AppState>();
        validate_session_model(&state, id)?;
    }
    let slot = begin_run(&app, id)?;
    spawn_run(app, id, RunInput::Turn(TurnInput::retry()), slot);
    Ok(())
}

#[tauri::command]
pub async fn cancel_turn(app: AppHandle, session_id: String) -> ApiResult<()> {
    let id = parse_uuid(&session_id)?;
    let state = app.state::<AppState>();
    let cancel = state
        .runs
        .cancel_token(id)
        .ok_or_else(|| ApiError::new("not_running", "当前会话没有运行中的回合"))?;
    cancel.cancel();
    Ok(())
}

#[tauri::command]
pub async fn compact_session(app: AppHandle, session_id: String) -> ApiResult<()> {
    let id = parse_uuid(&session_id)?;
    {
        let state = app.state::<AppState>();
        validate_session_model(&state, id)?;
    }
    let slot = begin_run(&app, id)?;
    spawn_run(app, id, RunInput::Compact, slot);
    Ok(())
}

#[tauri::command]
pub fn list_skills(state: State<'_, AppState>) -> ApiResult<Vec<SkillInfo>> {
    let config = config_of(&state);
    let skills = build_skills(&state.paths, &config, &state.plugins)?;
    Ok(skills.skills().iter().map(|skill| skill.info()).collect())
}

#[tauri::command]
pub fn read_skill(state: State<'_, AppState>, name: String) -> ApiResult<String> {
    let config = config_of(&state);
    let skills = build_skills(&state.paths, &config, &state.plugins)?;
    skills.read(&name).map_err(ApiError::from)
}

#[tauri::command]
pub fn save_skill(
    state: State<'_, AppState>,
    name: String,
    content: String,
) -> ApiResult<Vec<SkillInfo>> {
    let config = config_of(&state);
    let mut skills = build_skills(&state.paths, &config, &state.plugins)?;
    skills.save(&name, &content).map_err(ApiError::from)?;
    Ok(skills.skills().iter().map(|skill| skill.info()).collect())
}

#[tauri::command]
pub fn delete_skill(state: State<'_, AppState>, name: String) -> ApiResult<Vec<SkillInfo>> {
    let config = config_of(&state);
    let mut skills = build_skills(&state.paths, &config, &state.plugins)?;
    skills.delete(&name).map_err(ApiError::from)?;
    Ok(skills.skills().iter().map(|skill| skill.info()).collect())
}

#[tauri::command]
pub fn set_skill_enabled(
    state: State<'_, AppState>,
    name: String,
    enabled: bool,
) -> ApiResult<Vec<SkillInfo>> {
    let mut config = config_of(&state);
    let mut skills = build_skills(&state.paths, &config, &state.plugins)?;
    let disabled = skills.set_enabled(&name, enabled).map_err(ApiError::from)?;
    config.skills_disabled = disabled;
    config.save(&state.paths.config_file)?;
    if let Ok(mut current) = state.config.write() {
        *current = config;
    };
    Ok(skills.skills().iter().map(|skill| skill.info()).collect())
}

#[tauri::command]
pub fn list_plugins(state: State<'_, AppState>) -> Vec<PluginInfo> {
    state.plugins.list()
}

#[tauri::command]
pub fn get_plugin_ui(
    state: State<'_, AppState>,
) -> std::collections::HashMap<String, PluginUiState> {
    state.plugins.ui_snapshot()
}

#[tauri::command]
pub fn read_plugin_ui_source(state: State<'_, AppState>, plugin_id: String) -> ApiResult<String> {
    state
        .plugins
        .ui_source(&plugin_id)
        .map_err(|error| ApiError::new("plugin", error))
}

#[tauri::command]
pub async fn set_plugin_enabled(
    app: AppHandle,
    plugin_id: String,
    enabled: bool,
) -> ApiResult<Vec<PluginInfo>> {
    {
        let state = app.state::<AppState>();
        ensure_idle(&state)?;
        let mut config = config_of(&state);
        if enabled {
            config.plugins_disabled.retain(|id| id != &plugin_id);
        } else if !config.plugins_disabled.contains(&plugin_id) {
            config.plugins_disabled.push(plugin_id.clone());
        }
        config.normalize();
        config.save(&state.paths.config_file)?;
        if let Ok(mut current) = state.config.write() {
            *current = config;
        };
    }
    let plugins = app.state::<AppState>().plugins.clone();
    plugins
        .set_enabled(&plugin_id, enabled)
        .await
        .map_err(|error| ApiError::new("plugin", error))?;
    Ok(plugins.list())
}

#[tauri::command]
pub async fn plugin_action(
    app: AppHandle,
    plugin_id: String,
    tool: String,
    args: Value,
) -> ApiResult<Value> {
    {
        let state = app.state::<AppState>();
        ensure_idle(&state)?;
    }
    let plugins = app.state::<AppState>().plugins.clone();
    plugins
        .action(&plugin_id, &tool, args)
        .await
        .map_err(|error| ApiError::new("plugin", error))
}

#[tauri::command]
pub fn list_mcp_servers(state: State<'_, AppState>) -> Vec<McpServerInfo> {
    state.mcp.list()
}

#[tauri::command]
pub async fn save_mcp_server(
    app: AppHandle,
    mut server: McpServerConfig,
) -> ApiResult<Vec<McpServerInfo>> {
    {
        let state = app.state::<AppState>();
        ensure_idle(&state)?;
        server.id = server.id.trim().to_string();
        server.name = server.name.trim().to_string();
        server.command = server
            .command
            .as_ref()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        server.url = server
            .url
            .as_ref()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        server.cwd = server
            .cwd
            .as_ref()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        validate_mcp_server(&server)?;
        let mut config = config_of(&state);
        if let Some(existing) = config
            .mcp_servers
            .iter_mut()
            .find(|item| item.id == server.id)
        {
            *existing = server;
        } else {
            config.mcp_servers.push(server);
        }
        config.normalize();
        config.save(&state.paths.config_file)?;
        if let Ok(mut current) = state.config.write() {
            *current = config;
        };
    }
    let state = app.state::<AppState>();
    let manager = state.mcp.clone();
    let configs = config_of(&state).mcp_servers;
    manager.sync(configs).await;
    Ok(manager.list())
}

#[tauri::command]
pub async fn delete_mcp_server(app: AppHandle, server_id: String) -> ApiResult<Vec<McpServerInfo>> {
    {
        let state = app.state::<AppState>();
        ensure_idle(&state)?;
        let mut config = config_of(&state);
        config.mcp_servers.retain(|item| item.id != server_id);
        config.save(&state.paths.config_file)?;
        if let Ok(mut current) = state.config.write() {
            *current = config;
        };
    }
    let state = app.state::<AppState>();
    let manager = state.mcp.clone();
    let configs = config_of(&state).mcp_servers;
    manager.sync(configs).await;
    Ok(manager.list())
}

#[tauri::command]
pub async fn set_mcp_enabled(
    app: AppHandle,
    server_id: String,
    enabled: bool,
) -> ApiResult<Vec<McpServerInfo>> {
    {
        let state = app.state::<AppState>();
        ensure_idle(&state)?;
        let mut config = config_of(&state);
        let server = config
            .mcp_servers
            .iter_mut()
            .find(|item| item.id == server_id)
            .ok_or_else(|| ApiError::new("not_found", format!("未找到 MCP 服务器 {server_id}")))?;
        server.enabled = enabled;
        config.save(&state.paths.config_file)?;
        if let Ok(mut current) = state.config.write() {
            *current = config;
        };
    }
    let state = app.state::<AppState>();
    let manager = state.mcp.clone();
    let configs = config_of(&state).mcp_servers;
    manager.sync(configs).await;
    Ok(manager.list())
}

#[tauri::command]
pub async fn refresh_mcp_servers(app: AppHandle) -> ApiResult<Vec<McpServerInfo>> {
    let configs = {
        let state = app.state::<AppState>();
        ensure_idle(&state)?;
        let configs = config_of(&state).mcp_servers;
        let manager = state.mcp.clone();
        drop(state);
        (manager, configs)
    };
    configs.0.reload(configs.1).await;
    Ok(configs.0.list())
}
