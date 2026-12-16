use projects_application::{SandboxRuntime, SandboxRuntimeError};
use shared_domain::ProjectId;
use shared_infrastructure::{SandboxEngine, SandboxEngineError};

#[derive(Clone)]
pub struct EngineSandboxRuntime {
    engine: SandboxEngine,
}

impl EngineSandboxRuntime {
    pub fn new(engine: SandboxEngine) -> Self {
        Self { engine }
    }

    fn to_runtime_error(err: SandboxEngineError) -> SandboxRuntimeError {
        SandboxRuntimeError(err.to_string())
    }
}

impl SandboxRuntime for EngineSandboxRuntime {
    async fn ensure_running(&self, project: ProjectId) -> Result<(), SandboxRuntimeError> {
        self.engine
            .ensure_running(project)
            .await
            .map_err(Self::to_runtime_error)
    }

    async fn remove(&self, project: ProjectId) -> Result<(), SandboxRuntimeError> {
        self.engine.remove(project).await.map_err(Self::to_runtime_error)
    }
}
