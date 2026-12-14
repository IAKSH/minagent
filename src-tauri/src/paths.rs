use std::path::PathBuf;

use serde::Serialize;
use tauri::{AppHandle, Manager};

use minagent_core::Config;

#[derive(Clone, Debug, Serialize)]
pub struct Paths {
    pub config_dir: PathBuf,
    pub data_dir: PathBuf,
    pub workspace: PathBuf,
    pub sessions_dir: PathBuf,
    pub skills_dir: PathBuf,
    pub plugins_dir: PathBuf,
    pub config_file: PathBuf,
}

impl Paths {
    pub fn resolve(app: &AppHandle, config: &Config) -> Result<Self, Box<dyn std::error::Error>> {
        let config_dir = app.path().app_config_dir()?;
        let data_dir = app.path().app_data_dir()?;
        let workspace = match config.workspace.as_deref() {
            Some(path) if !path.trim().is_empty() => PathBuf::from(path),
            _ => data_dir.join("workspace"),
        };
        let paths = Self {
            config_file: config_dir.join("config.json"),
            sessions_dir: data_dir.join("sessions"),
            skills_dir: config_dir.join("skills"),
            plugins_dir: config_dir.join("plugins"),
            config_dir,
            data_dir,
            workspace,
        };
        for dir in [
            &paths.config_dir,
            &paths.data_dir,
            &paths.sessions_dir,
            &paths.skills_dir,
            &paths.plugins_dir,
            &paths.workspace,
        ] {
            std::fs::create_dir_all(dir)?;
        }
        Ok(paths)
    }
}

