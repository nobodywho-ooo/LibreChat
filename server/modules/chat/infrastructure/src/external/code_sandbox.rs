use chat_application::{CodeSandbox, CodeSandboxError};
use chat_domain::CodeRun;
use shared_domain::ProjectId;
use shared_infrastructure::{SandboxEngine, SandboxEngineError};

#[derive(Clone)]
pub struct EngineCodeSandbox {
    engine: SandboxEngine,
}

impl EngineCodeSandbox {
    pub fn new(engine: SandboxEngine) -> Self {
        Self { engine }
    }

    fn to_sandbox_error(err: SandboxEngineError) -> CodeSandboxError {
        CodeSandboxError(err.to_string())
    }
}

impl CodeSandbox for EngineCodeSandbox {
    async fn run_bash(&self, project: ProjectId, command: &str) -> Result<CodeRun, CodeSandboxError> {
        // The container may be stopped, or gone after a host reboot.
        self.engine
            .ensure_running(project)
            .await
            .map_err(Self::to_sandbox_error)?;
        let output = self
            .engine
            .execute(project, &["bash", "-s"], command)
            .await
            .map_err(Self::to_sandbox_error)?;
        Ok(CodeRun {
            stdout: output.stdout,
            stderr: output.stderr,
            exit_code: output.exit_code,
            timed_out: output.timed_out,
        })
    }
}
