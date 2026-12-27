//! Background jobs: work one module enqueues for itself or for another, and each
//! project's sandbox container, so the API never waits on the container engine.

use anyhow::Context;
use audit_infrastructure::{Audit, RecordAuditEntryTask};
use std::time::Duration;

use chat_infrastructure::{
    Chat, EngineCodeSandbox, FsSkillCatalog, RemoveProjectConversationsTask, SandboxHarnessRuntime,
};
use projects_infrastructure::{EngineSandboxRuntime, SyncProjectSandboxTask};
use server::Shutdown;
use shared_application::Db;
use shared_infrastructure::{Config, JobWorkers, SandboxEngine, SandboxWorkspaces, Telemetry};

const HARNESS_CHECK_EVERY: Duration = Duration::from_secs(60);

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    Telemetry::init();
    let config = Config::from_env()?;
    let db = Db::connect(&config.database_url, config.db_max_connections)
        .await
        .context("connecting to Postgres")?;

    let mut workers = JobWorkers::new(&db);
    workers.spawn(RecordAuditEntryTask::new(db.clone(), Audit::default()));
    workers.spawn(RemoveProjectConversationsTask::new(
        db.clone(),
        Chat::build_conversation_service(),
    ));
    match config.sandbox {
        Some(sandbox) => {
            let workspaces = SandboxWorkspaces::open(&config.workspaces)
                .with_context(|| format!("opening {}", config.workspaces.dir.display()))?;
            let engine = SandboxEngine::connect(sandbox, workspaces)
                .await
                .context("connecting to the container engine")?;
            if let (Some(skills_dir), Some(api_url)) = (&config.harnesses_dir, &config.harness_api_url) {
                let harnesses = SandboxHarnessRuntime::new(
                    db.clone(),
                    EngineCodeSandbox::new(engine.clone()),
                    FsSkillCatalog::new(skills_dir.clone()),
                    api_url,
                );
                // Runs whose harness stopped without reporting, as when its sandbox restarted.
                tokio::spawn(harnesses.watch(HARNESS_CHECK_EVERY));
            }
            workers.spawn(SyncProjectSandboxTask::new(db, EngineSandboxRuntime::new(engine)));
        }
        // Sandbox jobs stay queued until a worker with SANDBOX_SOCKET runs them.
        None => tracing::warn!("SANDBOX_SOCKET is not set; project sandboxes are not synced"),
    }

    tracing::info!("worker started");
    workers.run_until(Shutdown::wait()).await
}
