use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use chat_application::SkillCatalog;
use chat_domain::Skill;
use serde::Deserialize;

#[derive(Deserialize)]
struct SkillFrontmatter {
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    metadata: HashMap<String, String>,
    #[serde(default, rename = "allowed-tools")]
    allowed_tools: AllowedTools,
}

// The skills format writes allowed-tools as one space-separated string; a list reads too.
#[derive(Default, Deserialize)]
#[serde(untagged)]
enum AllowedTools {
    #[default]
    None,
    Spaced(String),
    Listed(Vec<String>),
}

impl AllowedTools {
    fn into_names(self) -> Vec<String> {
        match self {
            Self::None => Vec::new(),
            Self::Spaced(names) => names.split_whitespace().map(str::to_owned).collect(),
            Self::Listed(names) => names,
        }
    }
}

#[derive(Debug, thiserror::Error)]
#[error("{path}: {reason}")]
struct UnreadableSkill {
    path: PathBuf,
    reason: String,
}

#[derive(Clone)]
pub struct FsSkillCatalog {
    dir: Arc<Path>,
}

impl FsSkillCatalog {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir: dir.into() }
    }

    // A skill that cannot be read is left out, so one broken folder does not hide the rest.
    fn read_all(dir: &Path) -> Vec<Skill> {
        let folders = match std::fs::read_dir(dir) {
            Ok(entries) => entries.filter_map(Result::ok).map(|entry| entry.path()),
            Err(err) => {
                tracing::warn!(error = %err, dir = %dir.display(), "reading the skills folder failed");
                return Vec::new();
            }
        };
        let mut folders: Vec<PathBuf> = folders.filter(|path| path.join("SKILL.md").is_file()).collect();
        folders.sort();
        folders
            .into_iter()
            .filter_map(|folder| match Self::read_skill(&folder) {
                Ok(skill) => Some(skill),
                Err(err) => {
                    tracing::warn!(error = %err, "skipping a skill that cannot be read");
                    None
                }
            })
            .collect()
    }

    fn read_skill(folder: &Path) -> Result<Skill, UnreadableSkill> {
        let path = folder.join("SKILL.md");
        let fail = |reason: String| UnreadableSkill {
            path: path.clone(),
            reason,
        };
        let text = std::fs::read_to_string(&path).map_err(|err| fail(err.to_string()))?;
        let (front, body) =
            Self::split_frontmatter(&text).ok_or_else(|| fail("no frontmatter".to_owned()))?;
        let front: SkillFrontmatter = serde_yaml_ng::from_str(front).map_err(|err| fail(err.to_string()))?;
        let name = folder
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        Skill::new(
            &name,
            front.name,
            front.description,
            front.metadata,
            front.allowed_tools.into_names(),
            body.trim().to_owned(),
        )
        .map_err(|err| fail(err.to_string()))
    }

    fn split_frontmatter(text: &str) -> Option<(&str, &str)> {
        let rest = text.strip_prefix("---")?;
        let (front, body) = rest.split_once("\n---")?;
        Some((front, body.split_once('\n').map_or("", |(_, body)| body)))
    }
}

impl SkillCatalog for FsSkillCatalog {
    async fn list_skills(&self) -> Vec<Skill> {
        let dir = Arc::clone(&self.dir);
        tokio::task::spawn_blocking(move || Self::read_all(&dir))
            .await
            .unwrap_or_else(|err| {
                tracing::warn!(error = %err, "reading the skills folder failed");
                Vec::new()
            })
    }
}
