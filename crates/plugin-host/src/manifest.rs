use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{PluginError, Result};

fn default_timeout_ms() -> u64 {
    60_000
}

fn default_native_dir() -> String {
    "native".to_string()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PluginManifest {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub native: Option<NativeDecl>,
    #[serde(default)]
    pub tools: Vec<ToolDecl>,
    #[serde(default)]
    pub ui: Option<UiDecl>,
    #[serde(default)]
    pub skills: Vec<String>,
    #[serde(default = "default_timeout_ms")]
    pub timeout_ms: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NativeDecl {
    pub library: String,
    #[serde(default = "default_native_dir")]
    pub dir: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolDecl {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UiDecl {
    pub module: String,
}

impl PluginManifest {
    pub fn load(dir: &Path) -> Result<Self> {
        let path = dir.join("plugin.json");
        let text = std::fs::read_to_string(&path).map_err(|error| {
            PluginError::Manifest(format!("读取 {} 失败: {error}", path.display()))
        })?;
        let manifest: Self = serde_json::from_str(&text)
            .map_err(|error| PluginError::Manifest(format!("plugin.json 解析失败: {error}")))?;
        manifest.validate(dir)?;
        Ok(manifest)
    }

    pub fn validate(&self, dir: &Path) -> Result<()> {
        validate_id(&self.id)?;
        if self.name.trim().is_empty() || self.name.chars().count() > 60 {
            return Err(PluginError::Manifest("name 必须为 1..=60 字符".to_string()));
        }
        if self.tools.len() > 64 {
            return Err(PluginError::Manifest("工具数量超过 64".to_string()));
        }
        let mut seen = std::collections::HashSet::new();
        for tool in &self.tools {
            validate_tool_name(&tool.name)?;
            if !seen.insert(tool.name.clone()) {
                return Err(PluginError::Manifest(format!("重复工具名: {}", tool.name)));
            }
            if tool.description.trim().is_empty() || tool.description.chars().count() > 500 {
                return Err(PluginError::Manifest(format!(
                    "工具 {} 的 description 必须为 1..=500 字符",
                    tool.name
                )));
            }
            if !tool.parameters.is_object() || tool.parameters.get("type").and_then(Value::as_str) != Some("object") {
                return Err(PluginError::Manifest(format!(
                    "工具 {} 的 parameters 必须是 type=object 的 JSON Schema",
                    tool.name
                )));
            }
            if self.llm_tool_name(&tool.name).len() > 64 {
                return Err(PluginError::Manifest(format!(
                    "工具 {} 的 LLM 名称超过 64 字符",
                    tool.name
                )));
            }
        }
        if let Some(native) = &self.native {
            validate_library_name(&native.library)?;
            safe_relative(&native.dir)
                .ok_or_else(|| PluginError::Manifest("native.dir 必须是插件内的相对路径".to_string()))?;
        }
        if let Some(ui) = &self.ui {
            let path = safe_relative(&ui.module)
                .ok_or_else(|| PluginError::Manifest("ui.module 必须是相对路径".to_string()))?;
            let full = dir.join(path);
            let metadata = std::fs::metadata(&full).map_err(|error| {
                PluginError::Manifest(format!("ui.module 不存在: {} ({error})", full.display()))
            })?;
            if metadata.len() > 256 * 1024 {
                return Err(PluginError::Manifest("ui.module 超过 256KB".to_string()));
            }
        }
        if self.skills.len() > 64 {
            return Err(PluginError::Manifest("skills 数量超过 64".to_string()));
        }
        for skill in &self.skills {
            let path = safe_relative(skill)
                .ok_or_else(|| PluginError::Manifest(format!("非法技能路径: {skill}")))?;
            if !dir.join(path).is_file() {
                return Err(PluginError::Manifest(format!("技能文件不存在: {skill}")));
            }
        }
        if !(1_000..=600_000).contains(&self.timeout_ms) {
            return Err(PluginError::Manifest(
                "timeout_ms 必须在 1000..=600000".to_string(),
            ));
        }
        Ok(())
    }

    pub fn llm_tool_name(&self, tool: &str) -> String {
        format!("plugin_{}_{}", self.id.replace('-', "_"), tool)
    }

    /// Path of the native library for the current platform, if present.
    pub fn library_path(&self, dir: &Path) -> Result<Option<PathBuf>> {
        let Some(native) = &self.native else {
            return Ok(None);
        };
        let os = std::env::consts::OS;
        let Some(platform) = platform_name(os) else {
            return Err(PluginError::NotSupported(format!("平台 {os} 不支持原生插件")));
        };
        let arch = arch_name(os, std::env::consts::ARCH);
        let dir_path = safe_relative(&native.dir)
            .ok_or_else(|| PluginError::Manifest("native.dir 必须是相对路径".to_string()))?;
        let file = library_file_name(os, &native.library);
        let path = dir
            .join(dir_path)
            .join(platform)
            .join(arch)
            .join(file);
        Ok(path.is_file().then_some(path))
    }

    pub fn skill_paths(&self, dir: &Path) -> Vec<PathBuf> {
        self.skills
            .iter()
            .filter_map(|skill| safe_relative(skill).map(|path| dir.join(path)))
            .collect()
    }

    pub fn ui_source_path(&self, dir: &Path) -> Option<PathBuf> {
        self.ui
            .as_ref()
            .and_then(|ui| safe_relative(&ui.module).map(|path| dir.join(path)))
    }
}

pub fn platform_name(os: &str) -> Option<&'static str> {
    match os {
        "linux" => Some("linux"),
        "windows" => Some("windows"),
        "android" => Some("android"),
        _ => None,
    }
}

pub fn arch_name(os: &str, arch: &str) -> &'static str {
    match (os, arch) {
        ("android", "aarch64") => "arm64-v8a",
        ("android", "arm") => "armeabi-v7a",
        ("android", "x86_64") => "x86_64",
        ("android", "x86") => "x86",
        (_, "aarch64") => "aarch64",
        (_, "arm") => "armv7",
        (_, "x86_64") => "x86_64",
        (_, "x86") => "x86",
        _ => "unknown",
    }
}

pub fn library_file_name(os: &str, library: &str) -> String {
    if os == "windows" {
        format!("{library}.dll")
    } else {
        format!("lib{library}.so")
    }
}

fn validate_id(id: &str) -> Result<()> {
    let mut chars = id.chars();
    let Some(first) = chars.next() else {
        return Err(PluginError::Manifest("id 不能为空".to_string()));
    };
    let valid = (2..=32).contains(&id.len())
        && first.is_ascii_lowercase()
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_');
    if valid {
        Ok(())
    } else {
        Err(PluginError::Manifest(format!(
            "id 必须匹配 [a-z0-9][a-z0-9_-]{{1,31}}: {id}"
        )))
    }
}

fn validate_tool_name(name: &str) -> Result<()> {
    let valid = !name.is_empty()
        && name.len() <= 40
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    if valid {
        Ok(())
    } else {
        Err(PluginError::Manifest(format!(
            "工具名必须匹配 [a-z0-9_]{{1,40}}: {name}"
        )))
    }
}

fn validate_library_name(name: &str) -> Result<()> {
    let valid = !name.is_empty()
        && name.len() <= 40
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    if valid {
        Ok(())
    } else {
        Err(PluginError::Manifest(format!(
            "native.library 必须匹配 [a-z0-9_]{{1,40}}: {name}"
        )))
    }
}

pub fn safe_relative(value: &str) -> Option<PathBuf> {
    if value.trim().is_empty() || value.len() > 200 {
        return None;
    }
    let path = Path::new(value);
    if path.is_absolute() {
        return None;
    }
    if path.components().any(|component| {
        matches!(
            component,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    }) {
        return None;
    }
    Some(path.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(dir: &Path) -> PluginManifest {
        std::fs::create_dir_all(dir).ok();
        PluginManifest {
            id: "demo".to_string(),
            name: "Demo".to_string(),
            version: "0.1.0".to_string(),
            description: String::new(),
            native: Some(NativeDecl {
                library: "demo".to_string(),
                dir: "native".to_string(),
            }),
            tools: vec![ToolDecl {
                name: "hello".to_string(),
                description: "hello".to_string(),
                parameters: serde_json::json!({"type": "object"}),
            }],
            ui: None,
            skills: Vec::new(),
            timeout_ms: 1000,
        }
    }

    #[test]
    fn validates_good_manifest() {
        let dir = tempfile::tempdir().unwrap();
        manifest(dir.path()).validate(dir.path()).unwrap();
        assert_eq!(
            manifest(dir.path()).llm_tool_name("hello"),
            "plugin_demo_hello"
        );
    }

    #[test]
    fn rejects_bad_ids_and_tools() {
        let dir = tempfile::tempdir().unwrap();
        let mut bad = manifest(dir.path());
        bad.id = "Bad Id".to_string();
        assert!(bad.validate(dir.path()).is_err());
        let mut bad_tool = manifest(dir.path());
        bad_tool.tools[0].name = "Hello-World".to_string();
        assert!(bad_tool.validate(dir.path()).is_err());
        let mut bad_schema = manifest(dir.path());
        bad_schema.tools[0].parameters = serde_json::json!({"type": "string"});
        assert!(bad_schema.validate(dir.path()).is_err());
    }

    #[test]
    fn rejects_escaping_paths() {
        assert!(safe_relative("../x").is_none());
        assert!(safe_relative("/etc/passwd").is_none());
        assert!(safe_relative("skills/a.md").is_some());
    }

    #[test]
    fn maps_platform_directories() {
        assert_eq!(platform_name("linux"), Some("linux"));
        assert_eq!(platform_name("macos"), None);
        assert_eq!(arch_name("android", "aarch64"), "arm64-v8a");
        assert_eq!(arch_name("linux", "x86_64"), "x86_64");
        assert_eq!(library_file_name("windows", "demo"), "demo.dll");
        assert_eq!(library_file_name("linux", "demo"), "libdemo.so");
    }
}

