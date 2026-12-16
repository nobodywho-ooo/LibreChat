use projects_application::{ProjectSandboxService, SandboxRuntime};
use projects_domain::SandboxTarget;
use serde::{Deserialize, Serialize};
use shared_application::Db;
use shared_domain::{Actor, ProjectId};
use shared_infrastructure::JobPayload;
use sqlx::{Postgres, Transaction};
use underway::Task;
use underway::task::{Error as TaskError, Result as TaskResult};
use uuid::Uuid;

use crate::PgProjectRepository;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncProjectSandboxJob {
    pub project_id: Uuid,
    pub on_behalf_of: Option<Uuid>,
}

impl JobPayload for SyncProjectSandboxJob {
    const QUEUE: &'static str = "projects_sync_sandbox";
}

pub struct SyncProjectSandboxTask<R: SandboxRuntime> {
    db: Db,
    sandboxes: ProjectSandboxService<PgProjectRepository, R>,
}

impl<R: SandboxRuntime> SyncProjectSandboxTask<R> {
    pub fn new(db: Db, runtime: R) -> Self {
        Self {
            db,
            sandboxes: ProjectSandboxService::new(PgProjectRepository, runtime),
        }
    }

    async fn find_target(&self, project: ProjectId) -> TaskResult<SandboxTarget> {
        let mut tx = self.db.read(Actor::System).await.map_err(Self::to_retryable)?;
        let target = self
            .sandboxes
            .find_target(&mut tx, project)
            .await
            .map_err(Self::to_retryable)?;
        let committed = tx.commit(target).await.map_err(Self::to_retryable)?;
        Ok(committed.into_inner())
    }

    async fn apply_target(&self, project: ProjectId, target: SandboxTarget) -> TaskResult<()> {
        self.sandboxes
            .apply_target(project, target)
            .await
            .map_err(Self::to_retryable)
    }

    fn to_retryable(err: impl std::fmt::Display) -> TaskError {
        TaskError::Retryable(err.to_string())
    }
}

impl<R: SandboxRuntime + 'static> Task for SyncProjectSandboxTask<R> {
    type Input = SyncProjectSandboxJob;
    type Output = ();

    async fn execute(&self, _tx: Transaction<'_, Postgres>, job: SyncProjectSandboxJob) -> TaskResult<()> {
        // `_tx` only holds underway's lock on the task; the container calls below run
        // outside any transaction of ours.
        let project = ProjectId(job.project_id);
        let target = self.find_target(project).await?;
        self.apply_target(project, target).await?;
        // A delete committed while the container was being created enqueues its own job,
        // which another worker slot may have finished already. Checking again keeps a
        // container from outliving its project.
        if target == SandboxTarget::Running && self.find_target(project).await? == SandboxTarget::Removed {
            self.apply_target(project, SandboxTarget::Removed).await?;
        }
        Ok(())
    }
}
