use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use chat_application::{
    AnswerHarnessRunError, HarnessError, HarnessRunKey, HarnessRunService, HarnessRuntime, HarnessStart,
    StartHarnessRun,
};
use chat_domain::{HarnessResult, HarnessSpec, HarnessStatus};
use serde::Deserialize;
use serde_json::Value;
use shared_application::Db;
use shared_domain::Actor;

use crate::PgHarnessRunRepository;

#[derive(Deserialize)]
struct SkillFrontmatter {
    name: String,
    description: String,
    #[serde(default)]
    metadata: HashMap<String, String>,
}

#[derive(Clone)]
pub struct SandboxHarnessRuntime {
    db: Db,
    runs: HarnessRunService<PgHarnessRunRepository>,
    skills_dir: Arc<Path>,
}

impl SandboxHarnessRuntime {
    pub fn new(db: Db, skills_dir: PathBuf) -> Self {
        Self {
            db,
            runs: HarnessRunService::new(PgHarnessRunRepository),
            skills_dir: skills_dir.into(),
        }
    }

    pub fn read_skills(dir: &Path) -> Result<Vec<HarnessSpec>, HarnessError> {
        let mut skills: Vec<_> = std::fs::read_dir(dir)
            .map_err(Self::to_error)?
            .filter_map(Result::ok)
            .map(|entry| entry.path().join("SKILL.md"))
            .filter(|path| path.is_file())
            .collect();
        skills.sort();
        let mut harnesses = Vec::new();
        for path in skills {
            let text = std::fs::read_to_string(&path).map_err(Self::to_error)?;
            let spec = Self::parse_skill(&text)
                .map_err(|err| HarnessError::Failed(format!("{}: {err}", path.display())))?;
            harnesses.extend(spec);
        }
        Ok(harnesses)
    }

    // Skills without harness metadata are plain skills, not harnesses.
    fn parse_skill(text: &str) -> Result<Option<HarnessSpec>, HarnessError> {
        let front = text
            .strip_prefix("---")
            .and_then(|rest| rest.split_once("\n---"))
            .map(|(front, _)| front)
            .ok_or_else(|| HarnessError::Failed("SKILL.md has no frontmatter".to_owned()))?;
        let mut skill: SkillFrontmatter = serde_yaml_ng::from_str(front).map_err(Self::to_error)?;
        let Some(entry) = skill.metadata.remove("harness-entry") else {
            return Ok(None);
        };
        Ok(Some(HarnessSpec {
            name: skill.name,
            description: skill.description,
            inputs: skill.metadata.remove("harness-inputs").unwrap_or_default(),
            entry,
        }))
    }

    fn to_error(err: impl std::fmt::Display) -> HarnessError {
        HarnessError::Failed(err.to_string())
    }
}

impl HarnessRuntime for SandboxHarnessRuntime {
    async fn list_harnesses(&self) -> Vec<HarnessSpec> {
        let dir = Arc::clone(&self.skills_dir);
        match tokio::task::spawn_blocking(move || Self::read_skills(&dir)).await {
            Ok(Ok(harnesses)) => harnesses,
            Ok(Err(err)) => {
                tracing::warn!(error = %err, "reading the harness skills failed");
                Vec::new()
            }
            Err(err) => {
                tracing::warn!(error = %err, "reading the harness skills failed");
                Vec::new()
            }
        }
    }

    async fn start(&self, start: HarnessStart) -> Result<(), HarnessError> {
        let inputs: Value = serde_json::from_str(&start.inputs)
            .map_err(|err| HarnessError::InvalidInputs(err.to_string()))?;
        if !inputs.is_object() {
            return Err(HarnessError::InvalidInputs(
                "the inputs must be a JSON object".to_owned(),
            ));
        }
        let project = start
            .project
            .ok_or_else(|| HarnessError::InvalidInputs("harnesses run in a project".to_owned()))?;
        let mut tx = self.db.write(Actor::System).await.map_err(Self::to_error)?;
        self.runs
            .start(
                &mut tx,
                StartHarnessRun {
                    id: start.key.run,
                    started_by: start.user,
                    conversation_id: start.key.conversation,
                    project_id: project,
                    harness: start.spec.name,
                    inputs: inputs.to_string(),
                },
            )
            .await
            .map_err(Self::to_error)?;
        tx.commit(()).await.map_err(Self::to_error)?.into_inner();
        Ok(())
    }

    async fn find_status(&self, key: HarnessRunKey) -> Result<Option<HarnessStatus>, HarnessError> {
        let mut tx = self.db.read(Actor::System).await.map_err(Self::to_error)?;
        let run = self
            .runs
            .find_in_conversation(&mut tx, key.conversation, key.run)
            .await
            .map_err(Self::to_error)?;
        let status = run.map(|run| run.to_status());
        Ok(tx.commit(status).await.map_err(Self::to_error)?.into_inner())
    }

    async fn send_answer(&self, key: HarnessRunKey, text: &str) -> Result<bool, HarnessError> {
        let mut tx = self.db.write(Actor::System).await.map_err(Self::to_error)?;
        let answered = match self
            .runs
            .answer(&mut tx, key.conversation, key.run, text.to_owned())
            .await
        {
            Ok(()) => true,
            Err(AnswerHarnessRunError::NotFound | AnswerHarnessRunError::Rejected(_)) => false,
            Err(AnswerHarnessRunError::Database(err)) => return Err(Self::to_error(err)),
        };
        Ok(tx.commit(answered).await.map_err(Self::to_error)?.into_inner())
    }

    async fn find_result(&self, key: HarnessRunKey) -> Result<Option<HarnessResult>, HarnessError> {
        let mut tx = self.db.read(Actor::System).await.map_err(Self::to_error)?;
        let run = self
            .runs
            .find_in_conversation(&mut tx, key.conversation, key.run)
            .await
            .map_err(Self::to_error)?;
        let result = run.and_then(|run| run.result().cloned());
        Ok(tx.commit(result).await.map_err(Self::to_error)?.into_inner())
    }
}
