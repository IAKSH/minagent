pub mod docs;
pub mod files;
pub mod image;
pub mod shell;
pub mod skill_tool;
pub mod web;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use serde::Serialize;
use serde_json::Value;
use tokio::sync::mpsc::UnboundedSender;
use tokio_util::sync::CancellationToken;

use crate::config::Config;
use crate::attachment::Attachment;
use crate::llm::ToolSpec;
use crate::runtime::ShellLauncher;
use crate::skills::Skill;

/// Streaming output source reported to the UI while a tool is running.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolOutputStream {
    Stdout,
    Stderr,
}

/// Incremental output emitted by a long-running tool.
#[derive(Clone, Debug)]
pub struct ToolOutputChunk {
    pub stream: ToolOutputStream,
    pub text: String,
}

#[derive(Clone)]
pub struct ToolCtx {
    pub workspace: PathBuf,
    pub cancel: CancellationToken,
    pub shell_timeout_secs: u64,
    pub max_output_chars: usize,
    pub skills: Vec<Skill>,
    pub shell_launcher: Option<Arc<dyn ShellLauncher>>,
    /// Set when the session explicitly requested a runtime that cannot be
    /// resolved; the shell tool must fail instead of silently using the host.
    pub shell_error: Option<String>,
    /// Optional channel for live output. Only `run_command` emits chunks today;
    /// tools that do not stream simply ignore it.
    pub live_output: Option<UnboundedSender<ToolOutputChunk>>,
}

#[derive(Clone, Debug)]
pub struct ToolOutput {
    pub content: String,
    pub is_error: bool,
    /// 工具读取到的图片等附件；由 Agent 持久化到对应的 tool 消息，
    /// 构建模型请求时再内联为图片内容。普通工具返回空列表。
    pub attachments: Vec<Attachment>,
}

impl ToolOutput {
    pub fn ok(content: impl Into<String>) -> Self {
        Self {
            content: content.into(),
            is_error: false,
            attachments: Vec::new(),
        }
    }

    pub fn ok_with_attachments(
        content: impl Into<String>,
        attachments: Vec<Attachment>,
    ) -> Self {
        Self {
            content: content.into(),
            is_error: false,
            attachments,
        }
    }

    pub fn err(content: impl Into<String>) -> Self {
        Self {
            content: format!("ERROR: {}", content.into()),
            is_error: true,
            attachments: Vec::new(),
        }
    }
}

#[async_trait]
pub trait Tool: Send + Sync {
    fn spec(&self) -> ToolSpec;
    async fn call(&self, args: Value, ctx: &ToolCtx) -> ToolOutput;
}

#[derive(Clone)]
pub struct ToolRegistry {
    tools: Vec<Arc<dyn Tool>>,
    by_name: HashMap<String, Arc<dyn Tool>>,
}

impl ToolRegistry {
    pub fn new(tools: Vec<Arc<dyn Tool>>) -> Self {
        let by_name = tools
            .iter()
            .map(|tool| (tool.spec().name, tool.clone()))
            .collect();
        Self { tools, by_name }
    }

    pub fn specs(&self) -> Vec<ToolSpec> {
        self.tools.iter().map(|tool| tool.spec()).collect()
    }

    pub fn len(&self) -> usize {
        self.tools.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tools.is_empty()
    }

    pub async fn call(&self, name: &str, args: Value, ctx: &ToolCtx) -> ToolOutput {
        let Some(tool) = self.by_name.get(name) else {
            return ToolOutput::err(format!("未知工具: {name}"));
        };
        let output = tool.call(args, ctx).await;
        ToolOutput {
            content: truncate_output(&output.content, ctx.max_output_chars),
            is_error: output.is_error,
            attachments: output.attachments,
        }
    }

    pub fn default_tools(config: &Config, skills: &[Skill]) -> Vec<Arc<dyn Tool>> {
        let mut tools: Vec<Arc<dyn Tool>> = vec![
            Arc::new(shell::RunCommandTool),
            Arc::new(files::ReadFileTool),
            Arc::new(files::WriteFileTool),
            Arc::new(files::ListDirTool),
            Arc::new(image::ReadImageTool),
            Arc::new(docs::DocumentInfoTool),
            Arc::new(docs::ReadDocumentTool),
            Arc::new(docs::SearchDocumentTool),
        ];
        if skills.iter().any(|skill| skill.enabled) {
            tools.push(Arc::new(skill_tool::LoadSkillTool::new(skills.to_vec())));
        }
        if config.web.enabled {
            tools.push(Arc::new(web::WebSearchTool::new(config.web.clone())));
            tools.push(Arc::new(web::WebFetchTool::new(config.web.clone())));
        }
        tools
    }
}

pub fn truncate_output(text: &str, max_chars: usize) -> String {
    if max_chars == 0 || text.chars().count() <= max_chars {
        return text.to_string();
    }
    let head_chars = (max_chars as f64 * 0.8) as usize;
    let tail_chars = max_chars.saturating_sub(head_chars);
    let head: String = text.chars().take(head_chars).collect();
    let tail: String = text
        .chars()
        .rev()
        .take(tail_chars)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let omitted = text.chars().count() - max_chars;
    format!("{head}\n\n…（省略约 {omitted} 字符）…\n\n{tail}")
}

pub fn resolve_path(workspace: &Path, raw: &str) -> PathBuf {
    let raw = raw.trim();
    if raw.is_empty() {
        return workspace.to_path_buf();
    }
    if raw == "~" {
        return home_dir().unwrap_or_else(|| workspace.to_path_buf());
    }
    if let Some(rest) = raw.strip_prefix("~/") {
        if let Some(home) = home_dir() {
            return home.join(rest);
        }
    }
    let path = Path::new(raw);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        workspace.join(path)
    }
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

pub fn arg_str<'a>(args: &'a Value, key: &str) -> std::result::Result<&'a str, String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| format!("缺少参数 {key}"))
}

pub fn optional_str(args: &Value, key: &str) -> Option<String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

pub fn optional_u64(args: &Value, key: &str) -> Option<u64> {
    args.get(key).and_then(Value::as_u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncates_long_output() {
        let text = "a".repeat(1000);
        let truncated = truncate_output(&text, 100);
        assert!(truncated.chars().count() < 200);
        assert!(truncated.contains("省略"));
    }

    #[test]
    fn resolves_relative_and_absolute() {
        let workspace = Path::new("/tmp/workspace");
        assert_eq!(
            resolve_path(workspace, "a.txt"),
            PathBuf::from("/tmp/workspace/a.txt")
        );
        assert_eq!(
            resolve_path(workspace, "/etc/hosts"),
            PathBuf::from("/etc/hosts")
        );
    }

    #[test]
    fn registers_web_tools_only_when_enabled() {
        let mut config = Config::default();
        let names = |tools: Vec<Arc<dyn Tool>>| {
            tools
                .iter()
                .map(|tool| tool.spec().name)
                .collect::<Vec<_>>()
        };
        let disabled = names(ToolRegistry::default_tools(&config, &[]));
        assert!(!disabled.iter().any(|name| name == "web_search"));
        assert!(!disabled.iter().any(|name| name == "web_fetch"));

        config.web.enabled = true;
        let enabled = names(ToolRegistry::default_tools(&config, &[]));
        assert!(enabled.iter().any(|name| name == "web_search"));
        assert!(enabled.iter().any(|name| name == "web_fetch"));
    }

    #[test]
    fn registers_document_tools_by_default() {
        let config = Config::default();
        let names = ToolRegistry::default_tools(&config, &[])
            .iter()
            .map(|tool| tool.spec().name)
            .collect::<Vec<_>>();
        for expected in [
            "document_info",
            "read_document",
            "search_document",
            "read_image",
        ] {
            assert!(
                names.iter().any(|name| name == expected),
                "missing {expected}"
            );
        }
    }
}
