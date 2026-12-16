#![allow(clippy::unwrap_used)]

mod common;

use std::sync::{Arc, Mutex};

use projects_application::{ProjectSandboxService, SandboxRuntime, SandboxRuntimeError};
use projects_domain::SandboxTarget;
use projects_infrastructure::PgProjectRepository;
use shared_application::Db;
use shared_domain::{Actor, ConversationsOnProjectDelete, ProjectId};

use common::{build_project_service, create_project, create_user};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RuntimeCall {
    EnsureRunning(ProjectId),
    Remove(ProjectId),
}

#[derive(Clone, Default)]
struct RecordingRuntime {
    calls: Arc<Mutex<Vec<RuntimeCall>>>,
}

impl SandboxRuntime for RecordingRuntime {
    async fn ensure_running(&self, project: ProjectId) -> Result<(), SandboxRuntimeError> {
        self.calls
            .lock()
            .unwrap()
            .push(RuntimeCall::EnsureRunning(project));
        Ok(())
    }

    async fn remove(&self, project: ProjectId) -> Result<(), SandboxRuntimeError> {
        self.calls.lock().unwrap().push(RuntimeCall::Remove(project));
        Ok(())
    }
}

async fn find_target(
    db: &Db,
    sandboxes: &ProjectSandboxService<PgProjectRepository, RecordingRuntime>,
    project: ProjectId,
) -> SandboxTarget {
    let mut tx = db.read(Actor::System).await.unwrap();
    let target = sandboxes.find_target(&mut tx, project).await.unwrap();
    tx.commit(target).await.unwrap().into_inner()
}

#[sqlx::test(migrations = "../../../migrations")]
async fn a_sandbox_runs_while_its_project_exists(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let id = create_project(&db, alice, "Sandboxed").await;
    let runtime = RecordingRuntime::default();
    let sandboxes = ProjectSandboxService::new(PgProjectRepository, runtime.clone());

    let running = find_target(&db, &sandboxes, id).await;
    sandboxes.apply_target(id, running).await.unwrap();

    let mut tx = db.write(alice).await.unwrap();
    build_project_service()
        .delete(&mut tx, id, ConversationsOnProjectDelete::Delete)
        .await
        .unwrap();
    tx.commit(()).await.unwrap().into_inner();
    let removed = find_target(&db, &sandboxes, id).await;
    sandboxes.apply_target(id, removed).await.unwrap();

    assert_eq!(
        (running, removed),
        (SandboxTarget::Running, SandboxTarget::Removed)
    );
    assert_eq!(
        *runtime.calls.lock().unwrap(),
        vec![RuntimeCall::EnsureRunning(id), RuntimeCall::Remove(id)]
    );
}
