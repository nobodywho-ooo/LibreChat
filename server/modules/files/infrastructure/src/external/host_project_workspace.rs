use std::io;

use axum::body::Body;
use files_application::{ProjectWorkspace, ProjectWorkspaceError};
use files_domain::{FolderSize, WorkspaceEntry, WorkspaceListing, WorkspacePath};
use futures::StreamExt;
use shared_domain::{ProjectId, UserId};
use shared_infrastructure::SandboxWorkspaces;
use tokio::io::AsyncWriteExt;

use super::ProjectDirectory;

pub struct WorkspaceDownload {
    pub file: tokio::fs::File,
    pub len: u64,
    pub name: String,
}

#[derive(Clone)]
pub struct HostProjectWorkspace {
    workspaces: SandboxWorkspaces,
    max_upload_bytes: u64,
}

impl HostProjectWorkspace {
    pub fn new(workspaces: SandboxWorkspaces, max_upload_bytes: u64) -> Self {
        Self {
            workspaces,
            max_upload_bytes,
        }
    }

    async fn run_in_directory<T: Send + 'static>(
        &self,
        project: ProjectId,
        work: impl FnOnce(&ProjectDirectory) -> Result<T, ProjectWorkspaceError> + Send + 'static,
    ) -> Result<T, ProjectWorkspaceError> {
        let workspaces = self.workspaces.clone();
        tokio::task::spawn_blocking(move || work(&ProjectDirectory::open(&workspaces, project)?))
            .await
            .map_err(|err| ProjectWorkspaceError::Unavailable(err.to_string()))?
    }

    fn to_unavailable(err: io::Error) -> ProjectWorkspaceError {
        ProjectWorkspaceError::Unavailable(err.to_string())
    }
}

impl ProjectWorkspace for HostProjectWorkspace {
    type Download = WorkspaceDownload;
    type Upload = Body;

    async fn list_entries(
        &self,
        project: ProjectId,
        dir: Option<WorkspacePath>,
    ) -> Result<WorkspaceListing, ProjectWorkspaceError> {
        self.run_in_directory(project, move |directory| directory.list_entries(dir.as_ref()))
            .await
    }

    async fn open_file(
        &self,
        project: ProjectId,
        path: WorkspacePath,
    ) -> Result<WorkspaceDownload, ProjectWorkspaceError> {
        let name = path.file_name().to_owned();
        let (file, len) = self
            .run_in_directory(project, move |directory| directory.open_file(&path))
            .await?;
        Ok(WorkspaceDownload {
            file: tokio::fs::File::from_std(file),
            len,
            name,
        })
    }

    async fn write_file(
        &self,
        project: ProjectId,
        path: WorkspacePath,
        body: Body,
        overwrite: bool,
        author: UserId,
    ) -> Result<WorkspaceEntry, ProjectWorkspaceError> {
        let target = path.clone();
        let (staged, file) = self
            .run_in_directory(project, move |directory| directory.stage_upload(&target, author))
            .await?;

        let mut file = tokio::fs::File::from_std(file);
        let mut body = body.into_data_stream();
        let mut written: u64 = 0;
        while let Some(chunk) = body.next().await {
            let chunk = chunk.map_err(|err| ProjectWorkspaceError::UploadBroken(err.to_string()))?;
            written += chunk.len() as u64;
            if written > self.max_upload_bytes {
                return Err(ProjectWorkspaceError::TooLarge);
            }
            file.write_all(&chunk).await.map_err(Self::to_unavailable)?;
        }
        file.flush().await.map_err(Self::to_unavailable)?;
        drop(file);

        self.run_in_directory(project, move |directory| {
            directory.place_upload(staged, &path, overwrite)
        })
        .await
    }

    async fn create_directory(
        &self,
        project: ProjectId,
        path: WorkspacePath,
        author: UserId,
    ) -> Result<WorkspaceEntry, ProjectWorkspaceError> {
        self.run_in_directory(project, move |directory| {
            directory.create_directory(&path, author)
        })
        .await
    }

    async fn measure_folders(
        &self,
        project: ProjectId,
        dir: Option<WorkspacePath>,
    ) -> Result<Vec<FolderSize>, ProjectWorkspaceError> {
        self.run_in_directory(project, move |directory| directory.measure_folders(dir.as_ref()))
            .await
    }

    async fn move_entry(
        &self,
        project: ProjectId,
        from: WorkspacePath,
        to: WorkspacePath,
    ) -> Result<WorkspaceEntry, ProjectWorkspaceError> {
        self.run_in_directory(project, move |directory| directory.move_entry(&from, &to))
            .await
    }

    async fn remove_entry(
        &self,
        project: ProjectId,
        path: WorkspacePath,
    ) -> Result<(), ProjectWorkspaceError> {
        self.run_in_directory(project, move |directory| directory.remove_entry(&path))
            .await
    }
}
