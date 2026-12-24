use std::io;
use std::process::{ExitStatus, Stdio};
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{json, Value};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::sync::mpsc::UnboundedSender;
use tokio::task::JoinHandle;
use tokio::time::MissedTickBehavior;

use crate::llm::ToolSpec;
use crate::runtime::ShellCommand;
use crate::tools::{
    arg_str, optional_str, optional_u64, resolve_path, truncate_output, Tool, ToolCtx, ToolOutput,
    ToolOutputChunk, ToolOutputStream,
};

pub struct RunCommandTool;

/// Platform-specific shell invocation, kept pure so both branches are testable.
pub fn shell_invocation(command: &str, windows: bool) -> (String, Vec<String>) {
    if windows {
        (
            "cmd".to_string(),
            vec!["/C".to_string(), command.to_string()],
        )
    } else {
        (
            "sh".to_string(),
            vec!["-c".to_string(), command.to_string()],
        )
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

        let resolved = if let Some(error) = &ctx.shell_error {
            Err(error.clone())
        } else if let Some(launcher) = &ctx.shell_launcher {
            launcher.command(&command, &cwd)
        } else {
            let (program, arguments) = shell_invocation(&command, cfg!(windows));
            Ok(ShellCommand {
                program,
                args: arguments,
                env: Vec::new(),
                clear_env: false,
            })
        };
        let resolved = match resolved {
            Ok(resolved) => resolved,
            Err(error) => return ToolOutput::err(error),
        };

        let mut process = tokio::process::Command::new(&resolved.program);
        process
            .args(&resolved.args)
            .current_dir(&cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        // GUI 进程没有宿主控制台；在 Windows 上直接启动 cmd.exe 等控制台程序
        // 会为它新建一个空白终端窗口，这里显式禁止创建。
        #[cfg(windows)]
        process.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        if resolved.clear_env {
            process.env_clear();
        }
        for (key, value) in &resolved.env {
            process.env(key, value);
        }

        let mut child = match process.spawn() {
            Ok(child) => child,
            Err(error) => {
                return ToolOutput::err(format!("无法启动命令（{}）: {error}", resolved.program))
            }
        };
        let Some(stdout) = child.stdout.take() else {
            let _ = child.kill().await;
            return ToolOutput::err("无法读取命令的标准输出");
        };
        let Some(stderr) = child.stderr.take() else {
            let _ = child.kill().await;
            return ToolOutput::err("无法读取命令的标准错误");
        };
        let mut stdout_task = tokio::spawn(read_stream(
            stdout,
            ToolOutputStream::Stdout,
            ctx.live_output.clone(),
        ));
        let mut stderr_task = tokio::spawn(read_stream(
            stderr,
            ToolOutputStream::Stderr,
            ctx.live_output.clone(),
        ));

        enum WaitOutcome {
            Finished(io::Result<(ExitStatus, Vec<u8>, Vec<u8>)>),
            Canceled,
            TimedOut,
        }

        let outcome = {
            let wait = async {
                let status = child.wait().await?;
                let stdout = (&mut stdout_task).await.map_err(join_error)??;
                let stderr = (&mut stderr_task).await.map_err(join_error)??;
                Ok::<_, io::Error>((status, stdout, stderr))
            };
            tokio::select! {
                _ = ctx.cancel.cancelled() => WaitOutcome::Canceled,
                result = tokio::time::timeout(Duration::from_secs(timeout_secs), wait) => {
                    match result {
                        Err(_) => WaitOutcome::TimedOut,
                        Ok(result) => WaitOutcome::Finished(result),
                    }
                }
            }
        };

        let (status, stdout, stderr) = match outcome {
            WaitOutcome::Finished(Ok(value)) => value,
            WaitOutcome::Finished(Err(error)) => {
                stop_process(child, stdout_task, stderr_task).await;
                return ToolOutput::err(format!("命令执行失败: {error}"));
            }
            WaitOutcome::Canceled => {
                stop_process(child, stdout_task, stderr_task).await;
                return ToolOutput::err("命令已取消（子进程已终止）");
            }
            WaitOutcome::TimedOut => {
                stop_process(child, stdout_task, stderr_task).await;
                return ToolOutput::err(format!("命令超时（{timeout_secs}s），已终止"));
            }
        };

        let stdout = String::from_utf8_lossy(&stdout).to_string();
        let stderr = String::from_utf8_lossy(&stderr).to_string();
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
        text.push_str(&format!("exit_code: {}", status.code().unwrap_or(-1)));
        ToolOutput {
            content: truncate_output(&text, ctx.max_output_chars),
            is_error: !status.success(),
            attachments: Vec::new(),
        }
    }
}

fn join_error(error: tokio::task::JoinError) -> io::Error {
    io::Error::new(io::ErrorKind::Other, error)
}

async fn stop_process(
    mut child: tokio::process::Child,
    stdout_task: JoinHandle<io::Result<Vec<u8>>>,
    stderr_task: JoinHandle<io::Result<Vec<u8>>>,
) {
    let _ = child.kill().await;
    stdout_task.abort();
    stderr_task.abort();
    let _ = stdout_task.await;
    let _ = stderr_task.await;
}

const READ_BUFFER_BYTES: usize = 8192;
const LIVE_BATCH_BYTES: usize = 16 * 1024;
const LIVE_FLUSH_INTERVAL: Duration = Duration::from_millis(50);

#[derive(Default)]
struct Utf8StreamDecoder {
    pending: Vec<u8>,
}

impl Utf8StreamDecoder {
    fn push(&mut self, bytes: &[u8]) -> String {
        let mut data = std::mem::take(&mut self.pending);
        data.extend_from_slice(bytes);
        let mut output = String::new();
        loop {
            if data.is_empty() {
                break;
            }
            match std::str::from_utf8(&data) {
                Ok(text) => {
                    output.push_str(text);
                    data.clear();
                    break;
                }
                Err(error) => {
                    let valid = error.valid_up_to();
                    let invalid = error.error_len();
                    if valid > 0 {
                        output.push_str(
                            std::str::from_utf8(&data[..valid]).expect("valid UTF-8 prefix"),
                        );
                        data.drain(..valid);
                    }
                    match invalid {
                        Some(length) => {
                            output.push('\u{FFFD}');
                            data.drain(..length);
                        }
                        None => break,
                    }
                }
            }
        }
        self.pending = data;
        output
    }

    fn finish(&mut self) -> String {
        if self.pending.is_empty() {
            return String::new();
        }
        let text = String::from_utf8_lossy(&self.pending).into_owned();
        self.pending.clear();
        text
    }
}

/// Read a pipe until EOF while optionally forwarding live chunks. The full
/// byte stream is still returned so the final tool output is unchanged.
async fn read_stream(
    mut reader: impl AsyncRead + Unpin + Send + 'static,
    stream: ToolOutputStream,
    sender: Option<UnboundedSender<ToolOutputChunk>>,
) -> io::Result<Vec<u8>> {
    let mut collected = Vec::new();
    let mut buffer = [0u8; READ_BUFFER_BYTES];
    let mut decoder = Utf8StreamDecoder::default();
    let mut pending = String::new();
    let mut flush = tokio::time::interval(LIVE_FLUSH_INTERVAL);
    flush.set_missed_tick_behavior(MissedTickBehavior::Delay);
    flush.tick().await;

    loop {
        tokio::select! {
            read = reader.read(&mut buffer) => {
                let n = read?;
                if n == 0 {
                    if let Some(sender) = sender.as_ref() {
                        pending.push_str(&decoder.finish());
                        let text = std::mem::take(&mut pending);
                        if !text.is_empty() {
                            let _ = sender.send(ToolOutputChunk { stream, text });
                        }
                    }
                    break;
                }
                collected.extend_from_slice(&buffer[..n]);
                if let Some(sender) = sender.as_ref() {
                    pending.push_str(&decoder.push(&buffer[..n]));
                    if pending.len() >= LIVE_BATCH_BYTES {
                        let text = std::mem::take(&mut pending);
                        let _ = sender.send(ToolOutputChunk { stream, text });
                    }
                }
            }
            _ = flush.tick(), if !pending.is_empty() => {
                if let Some(sender) = sender.as_ref() {
                    let text = std::mem::take(&mut pending);
                    if !text.is_empty() {
                        let _ = sender.send(ToolOutputChunk { stream, text });
                    }
                }
            }
        }
    }
    Ok(collected)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    use tokio_util::sync::CancellationToken;

    use crate::runtime::{ShellCommand, ShellLauncher};

    fn ctx(workspace: &std::path::Path) -> ToolCtx {
        ToolCtx {
            workspace: workspace.to_path_buf(),
            cancel: CancellationToken::new(),
            shell_timeout_secs: 5,
            max_output_chars: 10_000,
            skills: Vec::new(),
            shell_launcher: None,
            shell_error: None,
            live_output: None,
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

    struct Launcher;

    impl ShellLauncher for Launcher {
        fn command(
            &self,
            _command: &str,
            _cwd: &std::path::Path,
        ) -> std::result::Result<ShellCommand, String> {
            Ok(ShellCommand {
                program: "/bin/sh".to_string(),
                args: vec![
                    "-c".to_string(),
                    "printf '%s:%s' \"$MINAGENT_LAUNCHER\" \"$PATH\"".to_string(),
                ],
                env: vec![
                    ("MINAGENT_LAUNCHER".to_string(), "yes".to_string()),
                    ("PATH".to_string(), "/bin:/usr/bin".to_string()),
                ],
                clear_env: true,
            })
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn uses_launcher_and_clears_environment() {
        let workspace = std::env::temp_dir();
        let mut context = ctx(&workspace);
        context.shell_launcher = Some(Arc::new(Launcher));
        let output = RunCommandTool
            .call(json!({"command": "ignored"}), &context)
            .await;
        assert!(!output.is_error, "{}", output.content);
        assert!(output.content.contains("yes:/bin:/usr/bin"));
    }

    #[tokio::test]
    async fn reports_launcher_resolution_error() {
        let workspace = std::env::temp_dir();
        let mut context = ctx(&workspace);
        context.shell_error = Some("PRoot 环境不可用".to_string());
        let output = RunCommandTool
            .call(json!({"command": "echo should-not-run"}), &context)
            .await;
        assert!(output.is_error);
        assert!(output.content.contains("PRoot 环境不可用"));
    }

    #[test]
    fn decodes_utf8_across_live_chunk_boundaries() {
        let mut decoder = Utf8StreamDecoder::default();
        let bytes = "a你".as_bytes();
        assert_eq!(decoder.push(&bytes[..2]), "a");
        assert_eq!(decoder.push(&bytes[2..3]), "");
        assert_eq!(decoder.push(&bytes[3..]), "你");
        assert_eq!(decoder.finish(), "");

        assert_eq!(decoder.push(&[0x61, 0xFF]), "a\u{FFFD}");
        assert_eq!(decoder.push(&[0xE4, 0xBD]), "");
        assert_eq!(decoder.finish(), "\u{FFFD}");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn streams_stdout_before_command_finishes() {
        let workspace = std::env::temp_dir();
        let mut context = ctx(&workspace);
        let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel();
        context.live_output = Some(sender);
        let cancel = context.cancel.clone();
        let handle = tokio::spawn(async move {
            RunCommandTool
                .call(json!({"command": "printf live; sleep 5"}), &context)
                .await
        });
        let chunk = tokio::time::timeout(Duration::from_secs(3), receiver.recv())
            .await
            .expect("live output should arrive before the command exits")
            .expect("live output channel closed");
        assert_eq!(chunk.stream, ToolOutputStream::Stdout);
        assert_eq!(chunk.text, "live");
        cancel.cancel();
        let output = handle.await.unwrap();
        assert!(output.is_error);
        assert!(output.content.contains("已取消"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn streams_stderr_and_preserves_final_output() {
        let workspace = std::env::temp_dir();
        let mut context = ctx(&workspace);
        let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel();
        context.live_output = Some(sender);
        let output = RunCommandTool
            .call(
                json!({"command": "printf out; printf err >&2; exit 7"}),
                &context,
            )
            .await;
        assert!(output.is_error);
        assert!(output.content.contains("stdout:\nout"));
        assert!(output.content.contains("stderr:\nerr"));
        assert!(output.content.contains("exit_code: 7"));

        let mut stdout = String::new();
        let mut stderr = String::new();
        while let Ok(chunk) = receiver.try_recv() {
            match chunk.stream {
                ToolOutputStream::Stdout => stdout.push_str(&chunk.text),
                ToolOutputStream::Stderr => stderr.push_str(&chunk.text),
            }
        }
        assert!(stdout.contains("out"));
        assert!(stderr.contains("err"));
    }
}
