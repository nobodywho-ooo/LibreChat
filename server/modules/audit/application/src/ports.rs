use std::future::Future;

use audit_domain::AuditEntry;
use shared_application::{DbError, PageCursor, Tx};
use shared_domain::{ProjectId, ProjectRole, UserId};

use crate::AuditEntryView;

pub trait AuditEntryRepository: Send + Sync {
    fn insert_if_absent(
        &self,
        tx: &mut Tx,
        entry: &AuditEntry,
    ) -> impl Future<Output = Result<(), DbError>> + Send;

    fn find_project_role(
        &self,
        tx: &mut Tx,
        project: ProjectId,
        user: UserId,
    ) -> impl Future<Output = Result<Option<ProjectRole>, DbError>> + Send;

    fn list_by_project(
        &self,
        tx: &mut Tx,
        project: ProjectId,
        after: Option<PageCursor>,
        limit: u32,
    ) -> impl Future<Output = Result<Vec<AuditEntryView>, DbError>> + Send;
}
