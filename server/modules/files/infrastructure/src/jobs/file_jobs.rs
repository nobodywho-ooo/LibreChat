use files_application::FileJobs;
use shared_application::{DbError, Tx};
use shared_domain::AuditEvent;
use shared_infrastructure::{JobQueue, RecordAuditEntryJob};

#[derive(Clone, Copy, Default)]
pub struct PgFileJobs;

impl FileJobs for PgFileJobs {
    async fn enqueue_audit_entry(&self, tx: &mut Tx, event: AuditEvent) -> Result<(), DbError> {
        let job = RecordAuditEntryJob::new(tx.actor().user_id(), event);
        JobQueue::enqueue(tx, &job).await
    }
}
