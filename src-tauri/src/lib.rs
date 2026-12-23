mod commands;
mod events;
mod mcp_manager;
mod memory_indexer;
mod paths;
mod plugin_manager;
mod state;

use std::sync::{Arc, RwLock};

use tauri::Manager;

use minagent_core::{Config, SessionStore};
use minagent_core::memory::MemoryRuntime;
use minagent_proot::ProotRuntime;

use crate::mcp_manager::McpManager;
use crate::memory_indexer::MemoryIndexer;
use crate::paths::Paths;
use crate::plugin_manager::PluginManager;
use crate::state::AppState;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let handle = app.handle().clone();
            let config_file = handle
                .path()
                .app_config_dir()
                .map(|dir| dir.join("config.json"))?;
            let config = match Config::load(&config_file) {
                Ok(config) => config,
                Err(error) => {
                    eprintln!("读取配置失败，使用默认配置: {error}");
                    Config::default()
                }
            };
            let paths = Paths::resolve(&handle, &config)?;
            let sessions = SessionStore::new(&paths.sessions_dir)?;
            if let Err(error) = sessions.migrate_legacy_sessions(config.default_selection()) {
                eprintln!("迁移会话模型选择失败: {error}");
            }
            #[cfg(not(target_os = "android"))]
            let media = minagent_core::MediaServer::start()?;
            let plugins = Arc::new(PluginManager::new(handle.clone(), paths.clone(), &config));
            let mcp = Arc::new(McpManager::new(handle.clone()));
            let proot = Arc::new(ProotRuntime::new(paths.data_dir.join("proot")));
            let memory = Arc::new(MemoryRuntime::new(paths.data_dir.join("memory")));
            let memory_indexer = MemoryIndexer::spawn(
                handle.clone(),
                sessions.clone(),
                memory.clone(),
                config.memory.enabled,
            );
            let startup_sessions = sessions.clone();
            let startup_memory_config = config.memory.clone();
            let startup_workspace = paths.workspace.clone();
            let indexer_for_state = memory_indexer.clone();
            let mcp_configs = config.mcp_servers.clone();
            app.manage(AppState {
                paths,
                config: RwLock::new(config),
                sessions,
                #[cfg(not(target_os = "android"))]
                media,
                plugins: plugins.clone(),
                mcp: mcp.clone(),
                proot,
                runs: Default::default(),
                memory,
                memory_indexer: indexer_for_state,
            });
            memory_indexer.enqueue_startup(
                &startup_sessions,
                &startup_memory_config,
                &startup_workspace,
            );
            tauri::async_runtime::spawn(async move {
                plugins.load_all().await;
            });
            tauri::async_runtime::spawn(async move {
                mcp.load_all(mcp_configs).await;
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_config,
            commands::default_system_prompt,
            commands::save_config,
            commands::list_provider_models,
            commands::test_web_search,
            commands::get_memory_status,
            commands::test_memory_embedding,
            commands::index_memory_workspace,
            commands::rebuild_memory_index,
            commands::clear_memory_index,
            commands::app_info,
            commands::resolve_media_path,
            commands::list_sessions,
            commands::get_session,
            commands::new_session,
            commands::update_session_setup,
            commands::set_session_model,
            commands::set_session_reasoning,
            commands::rename_session,
            commands::delete_session,
            commands::save_attachment,
            commands::read_pdf_file,
            commands::send_message,
            commands::retry_turn,
            commands::cancel_turn,
            commands::compact_session,
            commands::get_status,
            commands::list_skills,
            commands::read_skill,
            commands::save_skill,
            commands::delete_skill,
            commands::set_skill_enabled,
            commands::list_plugins,
            commands::get_plugin_ui,
            commands::read_plugin_ui_source,
            commands::set_plugin_enabled,
            commands::plugin_action,
            commands::list_mcp_servers,
            commands::save_mcp_server,
            commands::delete_mcp_server,
            commands::set_mcp_enabled,
            commands::refresh_mcp_servers,
            commands::set_android_native_lib_dir,
            commands::proot_status,
            commands::install_proot_environment,
            commands::remove_proot_environment,
        ])
        .run(tauri::generate_context!())
        .expect("error while running MinAgent");
}
