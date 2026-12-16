use std::fs;
use std::path::Path;

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::llm::ToolSpec;
use crate::tools::{
    arg_str, optional_str, optional_u64, resolve_path, truncate_output, Tool, ToolCtx, ToolOutput,
};

const MAX_READ_BYTES: u64 = 2 * 1024 * 1024;
const MAX_WRITE_CHARS: usize = 5 * 1024 * 1024;

pub struct ReadFileTool;
pub struct WriteFileTool;
pub struct ListDirTool;

fn validate_path(path: &Path) -> std::result::Result<(), String> {
    if path.as_os_str().is_empty() {
        return Err("路径为空".to_string());
    }
    Ok(())
}

#[async_trait]
impl Tool for ReadFileTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "read_file".to_string(),
            description:
                "读取文本文件，返回带行号的内容。支持 offset/limit 分页；二进制或超大文件会报错。"
                    .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "文件路径（相对工作区或绝对路径）" },
                    "offset": { "type": "integer", "minimum": 1, "description": "起始行号（从 1 开始）" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 2000, "description": "最多读取行数，默认 400" }
                },
                "required": ["path"],
                "additionalProperties": false
            }),
        }
    }

    async fn call(&self, args: Value, ctx: &ToolCtx) -> ToolOutput {
        let raw_path = match arg_str(&args, "path") {
            Ok(path) => path,
            Err(error) => return ToolOutput::err(error),
        };
        let path = resolve_path(&ctx.workspace, raw_path);
        if let Err(error) = validate_path(&path) {
            return ToolOutput::err(error);
        }
        let metadata = match fs::metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) => return ToolOutput::err(format!("无法访问 {}: {error}", path.display())),
        };
        if metadata.is_dir() {
            return ToolOutput::err(format!("{} 是目录，请用 list_dir", path.display()));
        }
        if metadata.len() > MAX_READ_BYTES {
            return ToolOutput::err(format!(
                "文件过大（{} 字节，上限 {} 字节）",
                metadata.len(),
                MAX_READ_BYTES
            ));
        }
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) => return ToolOutput::err(format!("读取失败: {error}")),
        };
        let probe = &bytes[..bytes.len().min(8192)];
        if probe.contains(&0) {
            return ToolOutput::err("检测到二进制内容，拒绝读取");
        }
        let text = String::from_utf8_lossy(&bytes);
        let lines: Vec<&str> = text.lines().collect();
        if lines.is_empty() {
            return ToolOutput::ok(format!("{}（空文件）", path.display()));
        }
        let offset = optional_u64(&args, "offset").unwrap_or(1).max(1) as usize;
        let limit = optional_u64(&args, "limit").unwrap_or(400).clamp(1, 2000) as usize;
        let mut output = String::new();
        let selected = lines.iter().skip(offset - 1).take(limit);
        for (index, line) in selected.enumerate() {
            output.push_str(&format!("{:>6}\t{line}\n", offset + index));
        }
        let consumed = (offset - 1).saturating_add(limit);
        if consumed < lines.len() {
            output.push_str(&format!(
                "\n（共 {} 行，还有约 {} 行未显示；可增大 offset 继续读取）",
                lines.len(),
                lines.len() - consumed
            ));
        }
        ToolOutput::ok(truncate_output(&output, ctx.max_output_chars))
    }
}

#[async_trait]
impl Tool for WriteFileTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "write_file".to_string(),
            description: "写入完整文本内容到文件（覆盖），自动创建父目录。".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "文件路径（相对工作区或绝对路径）" },
                    "content": { "type": "string", "description": "完整文件内容" }
                },
                "required": ["path", "content"],
                "additionalProperties": false
            }),
        }
    }

    async fn call(&self, args: Value, ctx: &ToolCtx) -> ToolOutput {
        let raw_path = match arg_str(&args, "path") {
            Ok(path) => path,
            Err(error) => return ToolOutput::err(error),
        };
        let content = match arg_str(&args, "content") {
            Ok(content) => content,
            Err(error) => return ToolOutput::err(error),
        };
        if content.chars().count() > MAX_WRITE_CHARS {
            return ToolOutput::err(format!("内容过大（上限 {MAX_WRITE_CHARS} 字符）"));
        }
        let path = resolve_path(&ctx.workspace, raw_path);
        if let Some(parent) = path.parent() {
            if let Err(error) = fs::create_dir_all(parent) {
                return ToolOutput::err(format!("创建目录失败: {error}"));
            }
        }
        match fs::write(&path, content) {
            Ok(()) => ToolOutput::ok(format!(
                "已写入 {} 字节到 {}",
                content.len(),
                path.display()
            )),
            Err(error) => ToolOutput::err(format!("写入失败: {error}")),
        }
    }
}

#[async_trait]
impl Tool for ListDirTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "list_dir".to_string(),
            description: "列出目录内容（非递归），返回类型、大小与名称。".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "目录路径，默认工作区" }
                },
                "additionalProperties": false
            }),
        }
    }

    async fn call(&self, args: Value, ctx: &ToolCtx) -> ToolOutput {
        let path = optional_str(&args, "path")
            .map(|value| resolve_path(&ctx.workspace, &value))
            .unwrap_or_else(|| ctx.workspace.clone());
        let entries = match fs::read_dir(&path) {
            Ok(entries) => entries,
            Err(error) => return ToolOutput::err(format!("无法列出 {}: {error}", path.display())),
        };
        let mut items = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let metadata = match entry.metadata() {
                Ok(metadata) => metadata,
                Err(_) => continue,
            };
            let kind = if metadata.is_dir() { "d" } else { "f" };
            let size = if metadata.is_dir() {
                "-".to_string()
            } else {
                metadata.len().to_string()
            };
            items.push((name, kind, size));
        }
        items.sort_by(|a, b| a.0.cmp(&b.0));
        let total = items.len();
        let mut output = String::new();
        for (name, kind, size) in items.iter().take(500) {
            output.push_str(&format!("{kind} {size:>10} {name}\n"));
        }
        if total > 500 {
            output.push_str(&format!("\n（共 {total} 项，仅显示前 500 项）"));
        }
        if total == 0 {
            output.push_str("（空目录）");
        }
        ToolOutput::ok(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio_util::sync::CancellationToken;

    fn temp_workspace() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("minagent-files-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn ctx(workspace: &std::path::Path) -> ToolCtx {
        ToolCtx {
            workspace: workspace.to_path_buf(),
            cancel: CancellationToken::new(),
            shell_timeout_secs: 5,
            max_output_chars: 100_000,
            skills: Vec::new(),
            shell_launcher: None,
            shell_error: None,
            live_output: None,
        }
    }

    #[tokio::test]
    async fn writes_and_reads() {
        let workspace = temp_workspace();
        let context = ctx(&workspace);
        let written = WriteFileTool
            .call(
                json!({"path": "sub/a.txt", "content": "line1\nline2\nline3"}),
                &context,
            )
            .await;
        assert!(!written.is_error, "{}", written.content);
        let read = ReadFileTool
            .call(json!({"path": "sub/a.txt"}), &context)
            .await;
        assert!(read.content.contains("1\tline1"));
        assert!(read.content.contains("3\tline3"));
        let listed = ListDirTool.call(json!({"path": "sub"}), &context).await;
        assert!(listed.content.contains("a.txt"));
        std::fs::remove_dir_all(workspace).ok();
    }

    #[tokio::test]
    async fn reads_offset_and_limit() {
        let workspace = temp_workspace();
        let context = ctx(&workspace);
        WriteFileTool
            .call(
                json!({"path": "a.txt", "content": "1\n2\n3\n4\n5"}),
                &context,
            )
            .await;
        let read = ReadFileTool
            .call(json!({"path": "a.txt", "offset": 2, "limit": 2}), &context)
            .await;
        assert!(read.content.contains("2\t2"));
        assert!(read.content.contains("3\t3"));
        assert!(!read.content.contains("4\t4"));
        std::fs::remove_dir_all(workspace).ok();
    }

    #[tokio::test]
    async fn rejects_binary() {
        let workspace = temp_workspace();
        let context = ctx(&workspace);
        std::fs::write(workspace.join("bin"), [0u8, 1, 2, 3]).unwrap();
        let read = ReadFileTool.call(json!({"path": "bin"}), &context).await;
        assert!(read.is_error);
        std::fs::remove_dir_all(workspace).ok();
    }

    #[tokio::test]
    async fn file_tools_ignore_shell_runtime_errors() {
        let workspace = temp_workspace();
        let mut context = ctx(&workspace);
        context.shell_error = Some("PRoot 环境不可用".to_string());
        let written = WriteFileTool
            .call(
                json!({"path": "runtime.txt", "content": "still works"}),
                &context,
            )
            .await;
        assert!(!written.is_error, "{}", written.content);
        let read = ReadFileTool
            .call(json!({"path": "runtime.txt"}), &context)
            .await;
        assert!(!read.is_error, "{}", read.content);
        assert!(read.content.contains("still works"));
        let listed = ListDirTool.call(json!({}), &context).await;
        assert!(!listed.is_error, "{}", listed.content);
        assert!(listed.content.contains("runtime.txt"));
        std::fs::remove_dir_all(workspace).ok();
    }
}
