use std::collections::HashMap;

use files_domain::{FilePolicy, FolderSize, WorkspaceEntry, WorkspaceListing, WorkspacePath};
use shared_application::{DbError, Tx};
use shared_domain::{AuditEvent, ProjectId, ProjectRole, UserId};

use crate::{
    FileJobs, FilePorts, ProjectMemberRepository, ProjectWorkspace, ProjectWorkspaceError, UserNameRepository,
};

#[derive(Clone)]
pub struct FileService<P: FilePorts> {
    members: P::Members,
    names: P::Names,
    workspace: P::Workspace,
    jobs: P::Jobs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileReadAccess {
    project: ProjectId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileWriteAccess {
    project: ProjectId,
    author: UserId,
}

#[derive(Debug, thiserror::Error)]
pub enum AuthorizeFilesError {
    #[error("not found")]
    NotFound,
    #[error("forbidden")]
    Forbidden,
    #[error(transparent)]
    Database(#[from] DbError),
}

#[derive(Debug, thiserror::Error)]
pub enum ListFilesError {
    #[error(transparent)]
    Workspace(#[from] ProjectWorkspaceError),
}

#[derive(Debug, thiserror::Error)]
pub enum MeasureFoldersError {
    #[error(transparent)]
    Workspace(#[from] ProjectWorkspaceError),
}

#[derive(Debug, thiserror::Error)]
pub enum DownloadFileError {
    #[error(transparent)]
    Workspace(#[from] ProjectWorkspaceError),
}

#[derive(Debug, thiserror::Error)]
pub enum UploadFileError {
    #[error(transparent)]
    Workspace(#[from] ProjectWorkspaceError),
}

#[derive(Debug, thiserror::Error)]
pub enum CreateDirectoryError {
    #[error(transparent)]
    Workspace(#[from] ProjectWorkspaceError),
}

#[derive(Debug, thiserror::Error)]
pub enum MoveEntryError {
    #[error(transparent)]
    Workspace(#[from] ProjectWorkspaceError),
}

#[derive(Debug, thiserror::Error)]
pub enum RemoveEntryError {
    #[error(transparent)]
    Workspace(#[from] ProjectWorkspaceError),
}

impl<P: FilePorts> FileService<P> {
    pub fn new(members: P::Members, names: P::Names, workspace: P::Workspace, jobs: P::Jobs) -> Self {
        Self {
            members,
            names,
            workspace,
            jobs,
        }
    }

    pub async fn authorize_read(
        &self,
        tx: &mut Tx,
        project: ProjectId,
    ) -> Result<FileReadAccess, AuthorizeFilesError> {
        let role = self.find_role(tx, project).await?;
        if !FilePolicy::can_read(tx.actor(), role) {
            return Err(AuthorizeFilesError::NotFound);
        }
        Ok(FileReadAccess { project })
    }

    pub async fn authorize_write(
        &self,
        tx: &mut Tx,
        project: ProjectId,
    ) -> Result<FileWriteAccess, AuthorizeFilesError> {
        let role = self.find_role(tx, project).await?;
        if !FilePolicy::can_read(tx.actor(), role) {
            return Err(AuthorizeFilesError::NotFound);
        }
        let author = tx.actor().user_id();
        match author {
            Some(author) if FilePolicy::can_write(tx.actor(), role) => {
                Ok(FileWriteAccess { project, author })
            }
            _ => Err(AuthorizeFilesError::Forbidden),
        }
    }

    pub async fn list(
        &self,
        access: &FileReadAccess,
        dir: Option<WorkspacePath>,
    ) -> Result<WorkspaceListing, ListFilesError> {
        let mut listing = self.workspace.list_entries(access.project, dir).await?;
        listing.entries.retain(|entry| !entry.is_hidden());
        Ok(listing)
    }

    pub async fn measure_folders(
        &self,
        access: &FileReadAccess,
        dir: Option<WorkspacePath>,
    ) -> Result<Vec<FolderSize>, MeasureFoldersError> {
        Ok(self.workspace.measure_folders(access.project, dir).await?)
    }

    pub async fn find_author_names<'e>(
        &self,
        tx: &mut Tx,
        entries: impl IntoIterator<Item = &'e WorkspaceEntry>,
    ) -> Result<HashMap<UserId, String>, DbError> {
        let mut authors: Vec<UserId> = entries.into_iter().filter_map(|entry| entry.created_by).collect();
        authors.sort_by_key(|author| author.0);
        authors.dedup();
        if authors.is_empty() {
            return Ok(HashMap::new());
        }
        self.names.list_names(tx, &authors).await
    }

    pub async fn download(
        &self,
        access: &FileReadAccess,
        path: WorkspacePath,
    ) -> Result<<P::Workspace as ProjectWorkspace>::Download, DownloadFileError> {
        Ok(self.workspace.open_file(access.project, path).await?)
    }

    pub async fn upload(
        &self,
        access: &FileWriteAccess,
        path: WorkspacePath,
        body: <P::Workspace as ProjectWorkspace>::Upload,
        overwrite: bool,
    ) -> Result<WorkspaceEntry, UploadFileError> {
        Ok(self
            .workspace
            .write_file(access.project, path, body, overwrite, access.author)
            .await?)
    }

    pub async fn create_directory(
        &self,
        access: &FileWriteAccess,
        path: WorkspacePath,
    ) -> Result<WorkspaceEntry, CreateDirectoryError> {
        Ok(self
            .workspace
            .create_directory(access.project, path, access.author)
            .await?)
    }

    pub async fn move_entry(
        &self,
        access: &FileWriteAccess,
        from: WorkspacePath,
        to: WorkspacePath,
    ) -> Result<WorkspaceEntry, MoveEntryError> {
        Ok(self.workspace.move_entry(access.project, from, to).await?)
    }

    pub async fn remove(
        &self,
        access: &FileWriteAccess,
        path: WorkspacePath,
    ) -> Result<(), RemoveEntryError> {
        Ok(self.workspace.remove_entry(access.project, path).await?)
    }

    pub async fn record_upload(
        &self,
        tx: &mut Tx,
        access: &FileWriteAccess,
        entry: &WorkspaceEntry,
    ) -> Result<(), DbError> {
        let event = AuditEvent::ProjectFileUploaded {
            project: access.project,
            path: entry.path.to_string(),
            size: entry.size,
        };
        self.jobs.enqueue_audit_entry(tx, event).await
    }

    pub async fn record_move(
        &self,
        tx: &mut Tx,
        access: &FileWriteAccess,
        from: &WorkspacePath,
        to: &WorkspacePath,
    ) -> Result<(), DbError> {
        let event = AuditEvent::ProjectFileMoved {
            project: access.project,
            from: from.to_string(),
            to: to.to_string(),
        };
        self.jobs.enqueue_audit_entry(tx, event).await
    }

    pub async fn record_removal(
        &self,
        tx: &mut Tx,
        access: &FileWriteAccess,
        path: &WorkspacePath,
    ) -> Result<(), DbError> {
        let event = AuditEvent::ProjectFileRemoved {
            project: access.project,
            path: path.to_string(),
        };
        self.jobs.enqueue_audit_entry(tx, event).await
    }

    async fn find_role(&self, tx: &mut Tx, project: ProjectId) -> Result<Option<ProjectRole>, DbError> {
        match tx.actor().user_id() {
            Some(user) => self.members.find_role(tx, project, user).await,
            None => Ok(None),
        }
    }
}
