use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

const SEED_CODE_REVIEW: &str = include_str!("../assets/skills/code-review/SKILL.md");
const SEED_RESEARCH: &str = include_str!("../assets/skills/research/SKILL.md");

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SkillSource {
    Builtin,
    User,
    Plugin { id: String },
}

#[derive(Clone, Debug)]
pub struct Skill {
    pub name: String,
    pub description: String,
    pub when_to_use: Option<String>,
    pub body: String,
    pub path: PathBuf,
    pub source: SkillSource,
    pub enabled: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct SkillInfo {
    pub name: String,
    pub description: String,
    pub source: SkillSource,
    pub enabled: bool,
    pub chars: usize,
}

impl Skill {
    pub fn info(&self) -> SkillInfo {
        SkillInfo {
            name: self.name.clone(),
            description: self.description.clone(),
            source: self.source.clone(),
            enabled: self.enabled,
            chars: self.body.chars().count(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct SkillStore {
    user_dir: PathBuf,
    plugin_files: Vec<(PathBuf, String)>,
    disabled: HashSet<String>,
    skills: Vec<Skill>,
}

impl SkillStore {
    pub fn load(
        user_dir: impl Into<PathBuf>,
        disabled: &[String],
        plugin_files: Vec<(PathBuf, String)>,
    ) -> Result<Self> {
        let user_dir = user_dir.into();
        std::fs::create_dir_all(&user_dir)?;
        seed_if_empty(&user_dir)?;
        let disabled: HashSet<String> = disabled.iter().cloned().collect();
        let mut store = Self {
            user_dir,
            plugin_files,
            disabled,
            skills: Vec::new(),
        };
        store.reload()?;
        Ok(store)
    }

    pub fn reload(&mut self) -> Result<()> {
        let mut skills: Vec<Skill> = scan_dir(&self.user_dir, SkillSource::User)?;
        for (path, plugin_id) in &self.plugin_files {
            match load_skill_file(path, SkillSource::Plugin { id: plugin_id.clone() }) {
                Ok(mut skill) => {
                    if skills.iter().any(|existing| existing.name == skill.name) {
                        skill.name = format!("{} (插件 {})", skill.name, plugin_id);
                    }
                    skills.push(skill);
                }
                Err(error) => eprintln!("skip plugin skill {:?}: {error}", path),
            }
        }
        for skill in &mut skills {
            skill.enabled = !self.disabled.contains(&skill.name);
        }
        self.skills = skills;
        Ok(())
    }

    pub fn skills(&self) -> &[Skill] {
        &self.skills
    }

    pub fn enabled(&self) -> Vec<Skill> {
        self.skills
            .iter()
            .filter(|skill| skill.enabled)
            .cloned()
            .collect()
    }

    pub fn get(&self, name: &str) -> Option<&Skill> {
        self.skills.iter().find(|skill| skill.name == name)
    }

    pub fn catalog(&self) -> String {
        self.skills
            .iter()
            .filter(|skill| skill.enabled)
            .map(|skill| format!("- {}: {}", skill.name, skill.description))
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn set_enabled(&mut self, name: &str, enabled: bool) -> Result<Vec<String>> {
        let skill = self
            .skills
            .iter_mut()
            .find(|skill| skill.name == name)
            .ok_or_else(|| Error::NotFound(format!("技能 {name}")))?;
        skill.enabled = enabled;
        if enabled {
            self.disabled.remove(name);
        } else {
            self.disabled.insert(name.to_string());
        }
        let mut disabled: Vec<String> = self.disabled.iter().cloned().collect();
        disabled.sort();
        Ok(disabled)
    }

    pub fn save(&mut self, name: &str, content: &str) -> Result<()> {
        validate_skill_name(name)?;
        let dir = self.user_dir.join(name);
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join("SKILL.md"), content)?;
        self.reload()
    }

    pub fn delete(&mut self, name: &str) -> Result<()> {
        let dir = self.user_dir.join(name);
        let canonical_user = self
            .user_dir
            .canonicalize()
            .unwrap_or_else(|_| self.user_dir.clone());
        let canonical_dir = dir.canonicalize().unwrap_or_else(|_| dir.clone());
        if !canonical_dir.starts_with(&canonical_user) {
            return Err(Error::Config("非法的技能路径".to_string()));
        }
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
        self.reload()
    }

    pub fn read(&self, name: &str) -> Result<String> {
        self.get(name)
            .map(|skill| skill.body.clone())
            .ok_or_else(|| Error::NotFound(format!("技能 {name}")))
    }
}

fn validate_skill_name(name: &str) -> Result<()> {
    let valid = !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .next()
            .map(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
            .unwrap_or(false)
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_');
    if valid {
        Ok(())
    } else {
        Err(Error::Config(
            "技能名只能包含小写字母、数字、- 和 _，且以字母或数字开头".to_string(),
        ))
    }
}

fn seed_if_empty(user_dir: &Path) -> Result<()> {
    let has_skill = std::fs::read_dir(user_dir)?.any(|entry| {
        entry
            .ok()
            .map(|entry| entry.path().join("SKILL.md").exists())
            .unwrap_or(false)
    });
    if has_skill {
        return Ok(());
    }
    let seeds = [("code-review", SEED_CODE_REVIEW), ("research", SEED_RESEARCH)];
    for (name, content) in seeds {
        let dir = user_dir.join(name);
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join("SKILL.md"), content)?;
    }
    Ok(())
}

fn scan_dir(dir: &Path, source: SkillSource) -> Result<Vec<Skill>> {
    let mut skills = Vec::new();
    if dir.join("SKILL.md").exists() {
        skills.push(load_skill_file(&dir.join("SKILL.md"), source.clone())?);
    }
    for entry in std::fs::read_dir(dir)? {
        let Ok(entry) = entry else { continue };
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let skill_file = path.join("SKILL.md");
        if skill_file.exists() {
            match load_skill_file(&skill_file, source.clone()) {
                Ok(skill) => skills.push(skill),
                Err(error) => eprintln!("skip skill {:?}: {error}", skill_file),
            }
        }
    }
    Ok(skills)
}

fn load_skill_file(path: &Path, source: SkillSource) -> Result<Skill> {
    let text = std::fs::read_to_string(path)?;
    let (frontmatter, body) = parse_frontmatter(&text);
    let dir_name = path
        .parent()
        .and_then(|parent| parent.file_name())
        .and_then(|name| name.to_str())
        .unwrap_or("skill")
        .to_string();
    let name = frontmatter
        .get("name")
        .cloned()
        .unwrap_or_else(|| dir_name.clone());
    let description = frontmatter
        .get("description")
        .cloned()
        .unwrap_or_else(|| first_line(&body));
    let when_to_use = frontmatter.get("when_to_use").cloned();
    Ok(Skill {
        name,
        description,
        when_to_use,
        body: body.trim().to_string(),
        path: path.to_path_buf(),
        source,
        enabled: true,
    })
}

fn parse_frontmatter(text: &str) -> (HashMap<String, String>, String) {
    let text = text.replace("\r\n", "\n");
    if !text.starts_with("---\n") {
        return (HashMap::new(), text);
    }
    let Some(end) = text[4..].find("\n---") else {
        return (HashMap::new(), text);
    };
    let header = &text[4..4 + end];
    let body_start = 4 + end + "\n---".len();
    let body = text[body_start..].trim_start_matches('\n').to_string();
    let mut map = HashMap::new();
    for line in header.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let key = key.trim().to_string();
        let mut value = value.trim().to_string();
        if value.len() >= 2
            && ((value.starts_with('"') && value.ends_with('"'))
                || (value.starts_with('\'') && value.ends_with('\'')))
        {
            value = value[1..value.len() - 1].to_string();
        }
        if !key.is_empty() {
            map.insert(key, value);
        }
    }
    (map, body)
}

fn first_line(body: &str) -> String {
    body.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(|line| line.trim_start_matches('#').trim().chars().take(160).collect())
        .unwrap_or_else(|| "未命名技能".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_frontmatter() {
        let text = "---\nname: demo\ndescription: \"A demo skill\"\n---\n\nBody here\n";
        let (frontmatter, body) = parse_frontmatter(text);
        assert_eq!(frontmatter.get("name").unwrap(), "demo");
        assert_eq!(frontmatter.get("description").unwrap(), "A demo skill");
        assert_eq!(body.trim(), "Body here");
    }

    #[test]
    fn tolerance_for_missing_frontmatter() {
        let (frontmatter, body) = parse_frontmatter("# Title\n\ntext");
        assert!(frontmatter.is_empty());
        assert_eq!(body, "# Title\n\ntext");
    }

    #[test]
    fn seed_loads_two_skills() {
        let dir = std::env::temp_dir().join(format!("minagent-skills-{}", uuid::Uuid::new_v4()));
        let mut store = SkillStore::load(&dir, &[], Vec::new()).unwrap();
        assert_eq!(store.skills().len(), 2);
        assert!(store.catalog().contains("code-review"));
        store.set_enabled("research", false).unwrap();
        assert_eq!(store.enabled().len(), 1);
        std::fs::remove_dir_all(dir).ok();
    }
}

