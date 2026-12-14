use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use serde::Serialize;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter};

use minagent_core::llm::ToolSpec;
use minagent_core::tools::{Tool, ToolCtx, ToolOutput};
use minagent_plugin_abi::ui::{PageSpec, SlotItem};
use minagent_plugin_abi::UiUpdate;
use minagent_plugin_host::manifest::ToolDecl;
use minagent_plugin_host::{
    HostHooks, NativePlugin, PluginManifest, PluginRuntimeInfo,
};

use crate::events;
use crate::paths::Paths;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginStatus {
    Ready,
    Disabled,
    Error,
}

#[derive(Clone, Debug, Serialize)]
pub struct PluginInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub status: PluginStatus,
    pub error: Option<String>,
    pub ui_module: Option<String>,
    pub tools: Vec<ToolDecl>,
    pub skills: Vec<String>,
    pub disabled: bool,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct PluginUiState {
    pub pages: Vec<PageSpec>,
    pub slots: HashMap<String, Vec<SlotItem>>,
    pub status: Option<String>,
}

struct LoadedPlugin {
    manifest: PluginManifest,
    native: Option<Arc<NativePlugin>>,
    status: PluginStatus,
    error: Option<String>,
    ui_source: Option<String>,
    disabled: bool,
}

struct PluginScanError {
    dir: String,
    error: String,
}

struct PluginHooks {
    app: AppHandle,
    plugin_id: String,
    ui: Arc<Mutex<HashMap<String, PluginUiState>>>,
    cancel: Arc<AtomicBool>,
}

impl HostHooks for PluginHooks {
    fn log(&self, level: i32, message: &str) {
        eprintln!("[plugin:{}] {message}", self.plugin_id);
        if level >= 2 {
            emit_plugin_notice(&self.app, &self.plugin_id, level, message);
        }
    }

    fn ui(&self, update: UiUpdate) {
        let snapshot = {
            let mut map = match self.ui.lock() {
                Ok(map) => map,
                Err(_) => return,
            };
            let state = map.entry(self.plugin_id.clone()).or_default();
            apply_ui_update(state, &update);
            state.clone()
        };
        emit_plugin_ui(&self.app, &self.plugin_id, &snapshot);
        if let UiUpdate::Notify { level, message } = update {
            let level = match level.as_str() {
                "error" => 2,
                "warn" => 1,
                _ => 0,
            };
            emit_plugin_notice(&self.app, &self.plugin_id, level, &message);
        }
    }

    fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }
}

fn apply_ui_update(state: &mut PluginUiState, update: &UiUpdate) {
    match update {
        UiUpdate::SetPage { page } => {
            if let Some(existing) = state.pages.iter_mut().find(|item| item.id == page.id) {
                *existing = page.clone();
            } else if state.pages.len() < 32 {
                state.pages.push(page.clone());
            }
        }
        UiUpdate::RemovePage { page_id } => {
            state.pages.retain(|page| page.id != *page_id);
        }
        UiUpdate::SetSlot { slot, items } => {
            state.slots.insert(slot.clone(), items.clone());
        }
        UiUpdate::SetStatus { text } => {
            state.status = Some(text.clone());
        }
        UiUpdate::Notify { .. } => {}
    }
}

fn emit_plugin_ui(app: &AppHandle, plugin_id: &str, state: &PluginUiState) {
    let _ = app.emit(
        events::CHANNEL,
        json!({
            "type": "plugin_ui_changed",
            "plugin_id": plugin_id,
            "state": state,
        }),
    );
}

fn emit_plugin_notice(app: &AppHandle, plugin_id: &str, level: i32, message: &str) {
    let level = match level {
        2 => "error",
        1 => "warn",
        _ => "info",
    };
    let _ = app.emit(
        events::CHANNEL,
        json!({
            "type": "plugin_notice",
            "plugin_id": plugin_id,
            "level": level,
            "message": message,
        }),
    );
}

fn emit_plugin_status(app: &AppHandle, info: &PluginInfo) {
    let _ = app.emit(
        events::CHANNEL,
        json!({
            "type": "plugin_status_changed",
            "plugin_id": info.id,
            "status": info.status,
            "error": info.error,
        }),
    );
}

pub struct PluginManager {
    app: AppHandle,
    paths: Paths,
    plugin_cancel: Arc<AtomicBool>,
    plugins: Mutex<HashMap<String, LoadedPlugin>>,
    scan_errors: Mutex<Vec<PluginScanError>>,
    ui: Arc<Mutex<HashMap<String, PluginUiState>>>,
    disabled: Mutex<HashSet<String>>,
    timeout_cap_ms: u64,
}

impl PluginManager {
    pub fn new(app: AppHandle, paths: Paths, config: &minagent_core::Config) -> Self {
        let disabled: HashSet<String> = config.plugins_disabled.iter().cloned().collect();
        Self {
            app,
            paths,
            plugin_cancel: Arc::new(AtomicBool::new(false)),
            plugins: Mutex::new(HashMap::new()),
            scan_errors: Mutex::new(Vec::new()),
            ui: Arc::new(Mutex::new(HashMap::new())),
            disabled: Mutex::new(disabled),
            timeout_cap_ms: config.agent.plugin_timeout_ms,
        }
    }

    pub fn cancel_flag(&self) -> Arc<AtomicBool> {
        self.plugin_cancel.clone()
    }

    pub async fn load_all(self: &Arc<Self>) {
        let this = self.clone();
        let _ = tokio::task::spawn_blocking(move || this.load_all_sync()).await;
    }

    fn load_all_sync(&self) {
        if let Err(error) = std::fs::create_dir_all(&self.paths.plugins_dir) {
            eprintln!("无法创建插件目录: {error}");
            return;
        }
        let Ok(entries) = std::fs::read_dir(&self.paths.plugins_dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let Some(id) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            let id = id.to_string();
            let disabled = self
                .disabled
                .lock()
                .map(|set| set.contains(&id))
                .unwrap_or(false);
            let manifest = match PluginManifest::load(&path) {
                Ok(manifest) => manifest,
                Err(error) => {
                    self.scan_errors.lock().unwrap().push(PluginScanError {
                        dir: id,
                        error: error.to_string(),
                    });
                    continue;
                }
            };
            let ui_source = manifest
                .ui_source_path(&path)
                .and_then(|source| std::fs::read_to_string(source).ok());
            if disabled {
                let loaded = LoadedPlugin {
                    manifest,
                    native: None,
                    status: PluginStatus::Disabled,
                    error: None,
                    ui_source,
                    disabled: true,
                };
                self.plugins.lock().unwrap().insert(id, loaded);
                continue;
            }
            self.load_into_map(&id, &path, manifest, ui_source);
        }
    }

    fn load_into_map(
        &self,
        id: &str,
        dir: &std::path::Path,
        manifest: PluginManifest,
        ui_source: Option<String>,
    ) {
        let hooks = Arc::new(PluginHooks {
            app: self.app.clone(),
            plugin_id: id.to_string(),
            ui: self.ui.clone(),
            cancel: self.plugin_cancel.clone(),
        });
        let sentinel = dir.join(".loading");
        let native = if manifest.native.is_some() {
            if sentinel.exists() {
                let loaded = LoadedPlugin {
                    manifest,
                    native: None,
                    status: PluginStatus::Error,
                    error: Some(
                        "上次插件初始化时崩溃，已跳过。禁用后再启用可重试".to_string(),
                    ),
                    ui_source,
                    disabled: false,
                };
                let info = plugin_info(id, &loaded);
                self.plugins.lock().unwrap().insert(id.to_string(), loaded);
                emit_plugin_status(&self.app, &info);
                return;
            }
            let _ = std::fs::write(&sentinel, b"loading");
            let info = PluginRuntimeInfo {
                plugin_dir: dir.display().to_string(),
                config_dir: self.paths.config_dir.display().to_string(),
                data_dir: self.paths.data_dir.display().to_string(),
                workspace: self.paths.workspace.display().to_string(),
                app_version: env!("CARGO_PKG_VERSION").to_string(),
                platform: std::env::consts::OS.to_string(),
                arch: std::env::consts::ARCH.to_string(),
            };
            match NativePlugin::load(dir, &manifest, hooks, &info) {
                Ok(plugin) => {
                    let _ = std::fs::remove_file(&sentinel);
                    Some(Arc::new(plugin))
                }
                Err(error) => {
                    let loaded = LoadedPlugin {
                        manifest,
                        native: None,
                        status: PluginStatus::Error,
                        error: Some(error.to_string()),
                        ui_source,
                        disabled: false,
                    };
                    let info = plugin_info(id, &loaded);
                    self.plugins.lock().unwrap().insert(id.to_string(), loaded);
                    emit_plugin_status(&self.app, &info);
                    return;
                }
            }
        } else {
            None
        };
        let loaded = LoadedPlugin {
            manifest,
            native,
            status: PluginStatus::Ready,
            error: None,
            ui_source,
            disabled: false,
        };
        let info = plugin_info(id, &loaded);
        let ui_snapshot = self
            .ui
            .lock()
            .map(|map| map.get(id).cloned())
            .ok()
            .flatten();
        self.plugins.lock().unwrap().insert(id.to_string(), loaded);
        emit_plugin_status(&self.app, &info);
        if let Some(state) = ui_snapshot {
            emit_plugin_ui(&self.app, id, &state);
        }
    }

    pub fn list(&self) -> Vec<PluginInfo> {
        let plugins = self.plugins.lock().unwrap();
        let mut infos: Vec<PluginInfo> = plugins
            .iter()
            .map(|(id, plugin)| plugin_info(id, plugin))
            .collect();
        drop(plugins);
        let errors = self.scan_errors.lock().unwrap();
        for error in errors.iter() {
            infos.push(PluginInfo {
                id: error.dir.clone(),
                name: error.dir.clone(),
                version: String::new(),
                description: String::new(),
                status: PluginStatus::Error,
                error: Some(error.error.clone()),
                ui_module: None,
                tools: Vec::new(),
                skills: Vec::new(),
                disabled: false,
            });
        }
        infos.sort_by(|a, b| a.name.cmp(&b.name));
        infos
    }

    pub fn ui_snapshot(&self) -> HashMap<String, PluginUiState> {
        self.ui.lock().map(|map| map.clone()).unwrap_or_default()
    }

    pub fn ui_source(&self, id: &str) -> Result<String, String> {
        let plugins = self.plugins.lock().map_err(|_| "插件锁中毒".to_string())?;
        let plugin = plugins
            .get(id)
            .ok_or_else(|| format!("未找到插件 {id}"))?;
        plugin
            .ui_source
            .clone()
            .ok_or_else(|| format!("插件 {id} 没有 ui.js"))
    }

    pub fn skill_files(&self) -> Vec<(std::path::PathBuf, String)> {
        let plugins = match self.plugins.lock() {
            Ok(plugins) => plugins,
            Err(_) => return Vec::new(),
        };
        let mut files = Vec::new();
        for (id, plugin) in plugins.iter() {
            if plugin.disabled || plugin.status != PluginStatus::Ready {
                continue;
            }
            for path in plugin
                .manifest
                .skill_paths(&self.paths.plugins_dir.join(id))
            {
                files.push((path, id.clone()));
            }
        }
        files
    }

    pub fn tools(&self) -> Vec<Arc<dyn Tool>> {
        let plugins = match self.plugins.lock() {
            Ok(plugins) => plugins,
            Err(_) => return Vec::new(),
        };
        let mut tools: Vec<Arc<dyn Tool>> = Vec::new();
        for (id, plugin) in plugins.iter() {
            if plugin.disabled || plugin.status != PluginStatus::Ready {
                continue;
            }
            let Some(native) = &plugin.native else { continue };
            for tool in &plugin.manifest.tools {
                tools.push(Arc::new(NativePluginTool {
                    llm_name: plugin.manifest.llm_tool_name(&tool.name),
                    plugin_id: id.clone(),
                    tool_name: tool.name.clone(),
                    description: tool.description.clone(),
                    parameters: tool.parameters.clone(),
                    plugin: native.clone(),
                    timeout_ms: plugin.manifest.timeout_ms.min(self.timeout_cap_ms.max(1000)),
                    cancel: self.plugin_cancel.clone(),
                }));
            }
        }
        tools
    }

    pub async fn set_enabled(self: &Arc<Self>, id: &str, enabled: bool) -> Result<(), String> {
        {
            let mut disabled = self.disabled.lock().map_err(|_| "插件锁中毒".to_string())?;
            if enabled {
                disabled.remove(id);
            } else {
                disabled.insert(id.to_string());
            }
        }
        if enabled {
            let already_ready = self
                .plugins
                .lock()
                .ok()
                .and_then(|plugins| plugins.get(id).map(|plugin| plugin.status == PluginStatus::Ready))
                .unwrap_or(false);
            if already_ready {
                let info = self
                    .plugins
                    .lock()
                    .ok()
                    .and_then(|plugins| plugins.get(id).map(|plugin| plugin_info(id, plugin)));
                if let Some(info) = info {
                    emit_plugin_status(&self.app, &info);
                }
                return Ok(());
            }
            let this = self.clone();
            let id = id.to_string();
            tokio::task::spawn_blocking(move || this.reload_one_sync(&id))
                .await
                .map_err(|error| error.to_string())?
        } else {
            if let Ok(mut plugins) = self.plugins.lock() {
                if let Some(plugin) = plugins.get_mut(id) {
                    plugin.disabled = true;
                    plugin.status = PluginStatus::Disabled;
                    plugin.error = None;
                    let info = plugin_info(id, plugin);
                    drop(plugins);
                    emit_plugin_status(&self.app, &info);
                }
            }
            Ok(())
        }
    }

    fn reload_one_sync(&self, id: &str) -> Result<(), String> {
        let dir = self.paths.plugins_dir.join(id);
        let _ = std::fs::remove_file(dir.join(".loading"));
        let manifest = PluginManifest::load(&dir).map_err(|error| error.to_string())?;
        let ui_source = manifest
            .ui_source_path(&dir)
            .and_then(|source| std::fs::read_to_string(source).ok());
        self.load_into_map(id, &dir, manifest, ui_source);
        let failed = self
            .plugins
            .lock()
            .ok()
            .and_then(|plugins| plugins.get(id).map(|plugin| plugin.status == PluginStatus::Error))
            .unwrap_or(false);
        if failed {
            Err(format!("插件 {id} 加载失败"))
        } else {
            Ok(())
        }
    }

    pub async fn action(&self, id: &str, tool: &str, args: Value) -> Result<Value, String> {
        let (plugin, timeout_ms) = {
            let plugins = self.plugins.lock().map_err(|_| "插件锁中毒".to_string())?;
            let plugin = plugins
                .get(id)
                .ok_or_else(|| format!("未找到插件 {id}"))?;
            if plugin.disabled || plugin.status != PluginStatus::Ready {
                return Err(format!("插件 {id} 当前不可用"));
            }
            if !plugin.manifest.tools.iter().any(|decl| decl.name == tool) {
                return Err(format!("插件 {id} 未声明工具 {tool}"));
            }
            let native = plugin
                .native
                .clone()
                .ok_or_else(|| format!("插件 {id} 没有原生实现"))?;
            (native, plugin.manifest.timeout_ms.min(self.timeout_cap_ms.max(1000)))
        };
        self.plugin_cancel.store(false, Ordering::SeqCst);
        let tool_name = tool.to_string();
        let handle = tokio::task::spawn_blocking(move || plugin.invoke(&tool_name, &args));
        match tokio::time::timeout(Duration::from_millis(timeout_ms), handle).await {
            Ok(Ok(Ok(value))) => Ok(value),
            Ok(Ok(Err(error))) => Err(error.to_string()),
            Ok(Err(join)) => Err(format!("插件线程失败: {join}")),
            Err(_) => {
                self.plugin_cancel.store(true, Ordering::SeqCst);
                Err(format!("插件调用超时（{timeout_ms}ms）"))
            }
        }
    }
}

fn plugin_info(id: &str, plugin: &LoadedPlugin) -> PluginInfo {
    PluginInfo {
        id: id.to_string(),
        name: plugin.manifest.name.clone(),
        version: plugin.manifest.version.clone(),
        description: plugin.manifest.description.clone(),
        status: plugin.status,
        error: plugin.error.clone(),
        ui_module: plugin
            .manifest
            .ui
            .as_ref()
            .map(|ui| ui.module.clone()),
        tools: plugin.manifest.tools.clone(),
        skills: plugin.manifest.skills.clone(),
        disabled: plugin.disabled,
    }
}

struct NativePluginTool {
    llm_name: String,
    plugin_id: String,
    tool_name: String,
    description: String,
    parameters: Value,
    plugin: Arc<NativePlugin>,
    timeout_ms: u64,
    cancel: Arc<AtomicBool>,
}

#[async_trait]
impl Tool for NativePluginTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: self.llm_name.clone(),
            description: format!("[插件 {}] {}", self.plugin_id, self.description),
            parameters: self.parameters.clone(),
        }
    }

    async fn call(&self, args: Value, ctx: &ToolCtx) -> ToolOutput {
        if ctx.cancel.is_cancelled() {
            return ToolOutput::err("插件调用已取消");
        }
        self.cancel.store(false, Ordering::SeqCst);
        let plugin = self.plugin.clone();
        let tool = self.tool_name.clone();
        let handle = tokio::task::spawn_blocking(move || plugin.invoke(&tool, &args));
        let result = tokio::select! {
            _ = ctx.cancel.cancelled() => {
                self.cancel.store(true, Ordering::SeqCst);
                return ToolOutput::err("插件调用已取消");
            }
            result = tokio::time::timeout(Duration::from_millis(self.timeout_ms), handle) => result,
        };
        match result {
            Ok(Ok(Ok(value))) => ToolOutput::ok(value_to_content(value)),
            Ok(Ok(Err(error))) => ToolOutput::err(format!("插件 {}: {error}", self.plugin_id)),
            Ok(Err(join)) => ToolOutput::err(format!("插件线程失败: {join}")),
            Err(_) => {
                self.cancel.store(true, Ordering::SeqCst);
                ToolOutput::err(format!("插件调用超时（{}ms）", self.timeout_ms))
            }
        }
    }
}

fn value_to_content(value: Value) -> String {
    match value {
        Value::String(text) => text,
        other => serde_json::to_string_pretty(&other).unwrap_or_else(|_| other.to_string()),
    }
}

