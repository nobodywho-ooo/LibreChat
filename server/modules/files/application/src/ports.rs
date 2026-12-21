use std::collections::HashMap;
use std::future::Future;

use files_domain::{FolderSize, WorkspaceEntry, WorkspaceListing, WorkspacePath};
use shared_application::{DbError, Tx};
use shared_domain::{AuditEvent, ProjectId, ProjectRole, UserId};

pub trait ProjectMemberRepository: Send + Sync {
    fn find_role(
        &self,
        tx: &mut Tx,
        project: ProjectId,
        user: UserId,
    ) -> impl Future<Output = Result<Option<ProjectRole>, DbError>> + Send;
}

pub trait UserNameRepository: Send + Sync {
    fn list_names(
        &self,
        tx: &mut Tx,
        users: &[UserId],
    ) -> impl Future<Output = Result<HashMap<UserId, String>, DbError>> + Send;
}

pub trait FileJobs: Send + Sync {
    fn enqueue_audit_entry(
        &self,
        tx: &mut Tx,
        event: AuditEvent,
    ) -> impl Future<Output = Result<(), DbError>> + Send;
}

#[derive(Debug, thiserror::Error)]
pub enum ProjectWorkspaceError {
    #[error("not found")]
    NotFound,
    #[error("already exists")]
    AlreadyExists,
    #[error("not a file")]
    NotAFile,
    #[error("not a directory")]
    NotADirectory,
    #[error("the parent directory does not exist")]
    MissingParent,
    #[error("a directory cannot move into itself")]
    InvalidMove,
    #[error("the file is too large")]
    TooLarge,
    #[error("the upload broke off: {0}")]
    UploadBroken(String),
    #[error("workspace unavailable: {0}")]
    Unavailable(String),
}

pub trait ProjectWorkspace: Send + Sync {
    type Download: Send;
    type Upload: Send;

    fn list_entries(
        &self,
        project: ProjectId,
        dir: Option<WorkspacePath>,
    ) -> impl Future<Output = Result<WorkspaceListing, ProjectWorkspaceError>> + Send;

    fn open_file(
        &self,
        project: ProjectId,
        path: WorkspacePath,
    ) -> impl Future<Output = Result<Self::Download, ProjectWorkspaceError>> + Send;

    fn write_file(
        &self,
        project: ProjectId,
        path: WorkspacePath,
        body: Self::Upload,
        overwrite: bool,
        author: UserId,
    ) -> impl Future<Output = Result<WorkspaceEntry, ProjectWorkspaceError>> + Send;

    fn create_directory(
        &self,
        project: ProjectId,
        path: WorkspacePath,
        author: UserId,
    ) -> impl Future<Output = Result<WorkspaceEntry, ProjectWorkspaceError>> + Send;

    fn measure_folders(
        &self,
        project: ProjectId,
        dir: Option<WorkspacePath>,
    ) -> impl Future<Output = Result<Vec<FolderSize>, ProjectWorkspaceError>> + Send;

    fn move_entry(
        &self,
        project: ProjectId,
        from: WorkspacePath,
        to: WorkspacePath,
    ) -> impl Future<Output = Result<WorkspaceEntry, ProjectWorkspaceError>> + Send;

    fn remove_entry(
        &self,
        project: ProjectId,
        path: WorkspacePath,
    ) -> impl Future<Output = Result<(), ProjectWorkspaceError>> + Send;
}

pub trait FilePorts: Clone + Send + Sync + 'static {
    type Members: ProjectMemberRepository + Clone;
    type Names: UserNameRepository + Clone;
    type Workspace: ProjectWorkspace + Clone;
    type Jobs: FileJobs + Clone;
}
