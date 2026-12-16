use async_trait::async_trait;
use serde_json::{json, Value};

use crate::llm::ToolSpec;
use crate::skills::Skill;
use crate::tools::{arg_str, Tool, ToolCtx, ToolOutput};

pub struct LoadSkillTool {
    skills: Vec<Skill>,
}

impl LoadSkillTool {
    pub fn new(skills: Vec<Skill>) -> Self {
        Self { skills }
    }
}

#[async_trait]
impl Tool for LoadSkillTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "load_skill".to_string(),
            description: "加载指定技能的完整说明。开始使用某技能前必须先调用它。".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "技能名，见系统提示的技能目录" }
                },
                "required": ["name"],
                "additionalProperties": false
            }),
        }
    }

    async fn call(&self, args: Value, _ctx: &ToolCtx) -> ToolOutput {
        let name = match arg_str(&args, "name") {
            Ok(name) => name,
            Err(error) => return ToolOutput::err(error),
        };
        match self
            .skills
            .iter()
            .find(|skill| skill.enabled && skill.name == name)
        {
            Some(skill) => ToolOutput::ok(format!("# 技能: {}\n\n{}", skill.name, skill.body)),
            None => {
                let available: Vec<&str> = self
                    .skills
                    .iter()
                    .filter(|skill| skill.enabled)
                    .map(|skill| skill.name.as_str())
                    .collect();
                ToolOutput::err(format!(
                    "未找到技能 {name}。可用技能: {}",
                    if available.is_empty() {
                        "（无）".to_string()
                    } else {
                        available.join(", ")
                    }
                ))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio_util::sync::CancellationToken;

    #[tokio::test]
    async fn loads_enabled_skill() {
        let skill = Skill {
            name: "demo".to_string(),
            description: "demo".to_string(),
            when_to_use: None,
            body: "do the thing".to_string(),
            path: std::path::PathBuf::from("x"),
            source: crate::skills::SkillSource::User,
            enabled: true,
        };
        let tool = LoadSkillTool::new(vec![skill]);
        let ctx = ToolCtx {
            workspace: std::env::temp_dir(),
            cancel: CancellationToken::new(),
            shell_timeout_secs: 5,
            max_output_chars: 10_000,
            skills: Vec::new(),
            shell_launcher: None,
            shell_error: None,
            live_output: None,
        };
        let output = tool.call(json!({"name": "demo"}), &ctx).await;
        assert!(output.content.contains("do the thing"));
        let missing = tool.call(json!({"name": "nope"}), &ctx).await;
        assert!(missing.is_error);
    }
}
