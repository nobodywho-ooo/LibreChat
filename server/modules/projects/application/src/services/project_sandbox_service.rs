use projects_domain::{ProjectPolicy, SandboxTarget};
use shared_application::{DbError, Tx};
use shared_domain::ProjectId;

use crate::{ProjectRepository, SandboxRuntime, SandboxRuntimeError};

#[derive(Clone)]
pub struct ProjectSandboxService<P: ProjectRepository, R: SandboxRuntime> {
    projects: P,
    runtime: R,
}

#[derive(Debug, thiserror::Error)]
pub enum FindSandboxTargetError {
    #[error("forbidden")]
    Forbidden,
    #[error(transparent)]
    Database(#[from] DbError),
}

#[derive(Debug, thiserror::Error)]
pub enum ApplySandboxTargetError {
    #[error(transparent)]
    Runtime(#[from] SandboxRuntimeError),
}

impl<P: ProjectRepository, R: SandboxRuntime> ProjectSandboxService<P, R> {
    pub fn new(projects: P, runtime: R) -> Self {
        Self { projects, runtime }
    }

    pub async fn find_target(
        &self,
        tx: &mut Tx,
        project: ProjectId,
    ) -> Result<SandboxTarget, FindSandboxTargetError> {
        if !ProjectPolicy::can_sync(tx.actor()) {
            return Err(FindSandboxTargetError::Forbidden);
        }
        let project = self.projects.find(tx, project).await?;
        Ok(SandboxTarget::for_project(project.as_ref()))
    }

    pub async fn apply_target(
        &self,
        project: ProjectId,
        target: SandboxTarget,
    ) -> Result<(), ApplySandboxTargetError> {
        match target {
            SandboxTarget::Running => self.runtime.ensure_running(project).await?,
            SandboxTarget::Removed => self.runtime.remove(project).await?,
        }
        Ok(())
    }
}
