use std::future::Future;

use projects_domain::{Project, ProjectRole};
use shared_application::{DbError, PageCursor, Tx};
use shared_domain::{AuditEvent, ConversationsOnProjectDelete, ProjectId, UserId};

use crate::{MemberCandidateView, ProjectSummaryView, ProjectView};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsertProjectOutcome {
    Inserted,
    NameTaken,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateProjectOutcome {
    Updated { version: i64 },
    NameTaken,
    Stale,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsertMemberOutcome {
    Inserted,
    UserNotFound,
}

pub trait ProjectRepository: Send + Sync {
    fn find(
        &self,
        tx: &mut Tx,
        id: ProjectId,
    ) -> impl Future<Output = Result<Option<Project>, DbError>> + Send;

    fn find_for_update(
        &self,
        tx: &mut Tx,
        id: ProjectId,
    ) -> impl Future<Output = Result<Option<Project>, DbError>> + Send;

    fn insert(
        &self,
        tx: &mut Tx,
        project: &Project,
    ) -> impl Future<Output = Result<InsertProjectOutcome, DbError>> + Send;

    fn update_details(
        &self,
        tx: &mut Tx,
        project: &Project,
    ) -> impl Future<Output = Result<UpdateProjectOutcome, DbError>> + Send;

    fn delete(&self, tx: &mut Tx, id: ProjectId) -> impl Future<Output = Result<(), DbError>> + Send;

    fn insert_member(
        &self,
        tx: &mut Tx,
        project: ProjectId,
        user: UserId,
        role: ProjectRole,
    ) -> impl Future<Output = Result<InsertMemberOutcome, DbError>> + Send;

    fn list_member_candidates(
        &self,
        tx: &mut Tx,
        project: ProjectId,
    ) -> impl Future<Output = Result<Vec<MemberCandidateView>, DbError>> + Send;

    fn update_member_role(
        &self,
        tx: &mut Tx,
        project: ProjectId,
        user: UserId,
        role: ProjectRole,
    ) -> impl Future<Output = Result<(), DbError>> + Send;

    fn delete_member(
        &self,
        tx: &mut Tx,
        project: ProjectId,
        user: UserId,
    ) -> impl Future<Output = Result<(), DbError>> + Send;

    fn find_view(
        &self,
        tx: &mut Tx,
        id: ProjectId,
    ) -> impl Future<Output = Result<Option<ProjectView>, DbError>> + Send;

    fn list_by_member(
        &self,
        tx: &mut Tx,
        member: UserId,
        after: Option<PageCursor>,
        limit: u32,
    ) -> impl Future<Output = Result<Vec<ProjectSummaryView>, DbError>> + Send;
}

pub trait ProjectJobs: Send + Sync {
    fn enqueue_sandbox_sync(
        &self,
        tx: &mut Tx,
        project: ProjectId,
    ) -> impl Future<Output = Result<(), DbError>> + Send;

    fn enqueue_conversation_removal(
        &self,
        tx: &mut Tx,
        project: ProjectId,
        choice: ConversationsOnProjectDelete,
    ) -> impl Future<Output = Result<(), DbError>> + Send;

    fn enqueue_audit_entry(
        &self,
        tx: &mut Tx,
        event: AuditEvent,
    ) -> impl Future<Output = Result<(), DbError>> + Send;
}

#[derive(Debug, thiserror::Error)]
#[error("sandbox runtime: {0}")]
pub struct SandboxRuntimeError(pub String);

pub trait SandboxRuntime: Send + Sync {
    fn ensure_running(
        &self,
        project: ProjectId,
    ) -> impl Future<Output = Result<(), SandboxRuntimeError>> + Send;

    fn remove(&self, project: ProjectId) -> impl Future<Output = Result<(), SandboxRuntimeError>> + Send;
}
