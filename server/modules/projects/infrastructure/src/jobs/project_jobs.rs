use projects_application::ProjectJobs;
use shared_application::{DbError, Tx};
use shared_domain::{AuditEvent, ConversationsOnProjectDelete, ProjectId};
use shared_infrastructure::{JobQueue, RecordAuditEntryJob, RemoveProjectConversationsJob};

use crate::SyncProjectSandboxJob;

#[derive(Clone, Copy, Default)]
pub struct PgProjectJobs;

impl ProjectJobs for PgProjectJobs {
    async fn enqueue_sandbox_sync(&self, tx: &mut Tx, project: ProjectId) -> Result<(), DbError> {
        let job = SyncProjectSandboxJob {
            project_id: project.0,
            on_behalf_of: tx.actor().user_id().map(|user| user.0),
        };
        JobQueue::enqueue(tx, &job).await
    }

    async fn enqueue_conversation_removal(
        &self,
        tx: &mut Tx,
        project: ProjectId,
        choice: ConversationsOnProjectDelete,
    ) -> Result<(), DbError> {
        let job = RemoveProjectConversationsJob {
            project_id: project.0,
            action: choice.into(),
            on_behalf_of: tx.actor().user_id().map(|user| user.0),
        };
        JobQueue::enqueue(tx, &job).await
    }

    async fn enqueue_audit_entry(&self, tx: &mut Tx, event: AuditEvent) -> Result<(), DbError> {
        let job = RecordAuditEntryJob::new(tx.actor().user_id(), event);
        JobQueue::enqueue(tx, &job).await
    }
}
