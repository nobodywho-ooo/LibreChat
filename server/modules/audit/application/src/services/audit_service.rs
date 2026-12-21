use audit_domain::{AuditEntry, AuditPolicy};
use shared_application::{DbError, Page, PageRequest, Tx};
use shared_domain::ProjectId;

use crate::{AuditEntryRepository, AuditEntryView};

#[derive(Clone, Default)]
pub struct AuditService<A: AuditEntryRepository> {
    entries: A,
}

#[derive(Debug, thiserror::Error)]
pub enum RecordAuditEntryError {
    #[error("forbidden")]
    Forbidden,
    #[error(transparent)]
    Database(#[from] DbError),
}

#[derive(Debug, thiserror::Error)]
pub enum ListAuditEntriesError {
    #[error("not found")]
    NotFound,
    #[error(transparent)]
    Database(#[from] DbError),
}

impl<A: AuditEntryRepository> AuditService<A> {
    pub fn new(entries: A) -> Self {
        Self { entries }
    }

    pub async fn record(&self, tx: &mut Tx, entry: AuditEntry) -> Result<(), RecordAuditEntryError> {
        if !AuditPolicy::can_record(tx.actor()) {
            return Err(RecordAuditEntryError::Forbidden);
        }
        self.entries.insert_if_absent(tx, &entry).await?;
        Ok(())
    }

    pub async fn list_by_project(
        &self,
        tx: &mut Tx,
        project: ProjectId,
        page: PageRequest,
    ) -> Result<Page<AuditEntryView>, ListAuditEntriesError> {
        let role = match tx.actor().user_id() {
            Some(user) => self.entries.find_project_role(tx, project, user).await?,
            None => None,
        };
        if !AuditPolicy::can_read_project_log(tx.actor(), role) {
            return Err(ListAuditEntriesError::NotFound);
        }
        let rows = self
            .entries
            .list_by_project(tx, project, page.after, page.count_rows_to_fetch())
            .await?;
        Ok(Page::from_rows(rows, page, AuditEntryView::to_cursor))
    }
}
