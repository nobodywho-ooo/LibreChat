use audit_domain::{AuditEntry, AuditEntryId};
use shared_application::Db;
use shared_domain::{Actor, UserId};
use shared_infrastructure::RecordAuditEntryJob;
use sqlx::{Postgres, Transaction};
use underway::Task;
use underway::task::{Error as TaskError, Result as TaskResult};

use crate::Audit;

pub struct RecordAuditEntryTask {
    db: Db,
    audit: Audit,
}

impl RecordAuditEntryTask {
    pub fn new(db: Db, audit: Audit) -> Self {
        Self { db, audit }
    }

    fn to_retryable(err: impl std::fmt::Display) -> TaskError {
        TaskError::Retryable(err.to_string())
    }
}

impl Task for RecordAuditEntryTask {
    type Input = RecordAuditEntryJob;
    type Output = ();

    async fn execute(&self, _tx: Transaction<'_, Postgres>, job: RecordAuditEntryJob) -> TaskResult<()> {
        let entry = AuditEntry::new(
            AuditEntryId(job.entry_id),
            job.occurred_at,
            job.on_behalf_of.map(UserId),
            job.event.into(),
        );
        let mut tx = self.db.write(Actor::System).await.map_err(Self::to_retryable)?;
        self.audit
            .record(&mut tx, entry)
            .await
            .map_err(Self::to_retryable)?;
        tx.commit(()).await.map_err(Self::to_retryable)?.into_inner();
        Ok(())
    }
}
