use std::process::Stdio;
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::llm::ToolSpec;
use crate::tools::{
    arg_str, optional_str, optional_u64, resolve_path, truncate_output, Tool, ToolCtx, ToolOutput,
};

pub struct RunCommandTool;

/// Platform-specific shell invocation, kept pure so both branches are testable.
pub fn shell_invocation(command: &str, windows: bool) -> (String, Vec<String>) {
    if windows {
        ("cmd".to_string(), vec!["/C".to_string(), command.to_string()])
    } else {
        ("sh".to_string(), vec!["-c".to_string(), command.to_string()])
    }
}

#[async_trait]
impl Tool for RunCommandTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "run_command".to_string(),
            description: "在工作区执行一条 shell 命令（Windows 用 cmd /C，其他平台用 sh -c）。返回 stdout、stderr 与退出码。".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "command": { "type": "string", "description": "要执行的命令" },
                    "cwd": { "type": "string", "description": "工作目录（相对工作区或绝对路径）" },
                    "timeout_secs": { "type": "integer", "minimum": 1, "maximum": 3600, "description": "超时秒数" }
                },
                "required": ["command"],
                "additionalProperties": false
            }),
        }
    }

    async fn call(&self, args: Value, ctx: &ToolCtx) -> ToolOutput {
        let command = match arg_str(&args, "command") {
            Ok(command) => command.to_string(),
            Err(error) => return ToolOutput::err(error),
        };
        let cwd = optional_str(&args, "cwd")
            .map(|value| resolve_path(&ctx.workspace, &value))
            .unwrap_or_else(|| ctx.workspace.clone());
        let timeout_secs = optional_u64(&args, "timeout_secs")
            .unwrap_or(ctx.shell_timeout_secs)
            .clamp(1, 3600);
        if !cwd.exists() {
            return ToolOutput::err(format!("工作目录不存在: {}", cwd.display()));
        }

        let (program, arguments) = shell_invocation(&command, cfg!(windows));
        let mut process = tokio::process::Command::new(&program);
        process
            .args(&arguments)
            .current_dir(&cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        let child = match process.spawn() {
            Ok(child) => child,
            Err(error) => return ToolOutput::err(format!("无法启动命令: {error}")),
        };
        let wait = async move { child.wait_with_output().await };

        let result = tokio::select! {
            _ = ctx.cancel.cancelled() => {
                return ToolOutput::err("命令已取消（子进程已终止）");
            }
            result = tokio::time::timeout(Duration::from_secs(timeout_secs), wait) => result,
        };

        let output = match result {
            Ok(Ok(output)) => output,
            Ok(Err(error)) => return ToolOutput::err(format!("命令执行失败: {error}")),
            Err(_) => return ToolOutput::err(format!("命令超时（{timeout_secs}s），已终止")),
        };

        let stdout = String::from_utf8_lossy(&output.stdout).to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).to_string();
        let mut text = String::new();
        if !stdout.trim().is_empty() {
            text.push_str("stdout:\n");
            text.push_str(stdout.trim_end());
            text.push('\n');
        }
        if !stderr.trim().is_empty() {
            text.push_str("stderr:\n");
            text.push_str(stderr.trim_end());
            text.push('\n');
        }
        if text.is_empty() {
            text.push_str("（无输出）\n");
        }
        text.push_str(&format!(
            "exit_code: {}",
            output.status.code().unwrap_or(-1)
        ));
        ToolOutput {
            content: truncate_output(&text, ctx.max_output_chars),
            is_error: !output.status.success(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio_util::sync::CancellationToken;

    fn ctx(workspace: &std::path::Path) -> ToolCtx {
        ToolCtx {
            workspace: workspace.to_path_buf(),
            cancel: CancellationToken::new(),
            shell_timeout_secs: 5,
            max_output_chars: 10_000,
            skills: Vec::new(),
        }
    }

    #[test]
    fn builds_platform_invocations() {
        let (program, args) = shell_invocation("echo hi", false);
        assert_eq!(program, "sh");
        assert_eq!(args, vec!["-c", "echo hi"]);
        let (program, args) = shell_invocation("echo hi", true);
        assert_eq!(program, "cmd");
        assert_eq!(args, vec!["/C", "echo hi"]);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn runs_command() {
        let workspace = std::env::temp_dir();
        let output = RunCommandTool
            .call(json!({"command": "echo hello"}), &ctx(&workspace))
            .await;
        assert!(!output.is_error, "{}", output.content);
        assert!(output.content.contains("hello"));
        assert!(output.content.contains("exit_code: 0"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn reports_nonzero_exit() {
        let workspace = std::env::temp_dir();
        let output = RunCommandTool
            .call(json!({"command": "exit 3"}), &ctx(&workspace))
            .await;
        assert!(output.is_error);
        assert!(output.content.contains("exit_code: 3"));
    }
}

