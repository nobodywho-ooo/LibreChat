use std::io;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};

use shared_domain::ProjectId;

use crate::WorkspacesConfig;

#[derive(Debug, Clone)]
pub struct SandboxWorkspaces {
    root: PathBuf,
}

impl SandboxWorkspaces {
    pub const FILES_DIR: &str = "files";
    pub const STAGING_DIR: &str = "staging";
    pub const SHARED_DIR_MODE: u32 = 0o1777;
    pub const USER_FILE_MODE: u32 = 0o644;

    pub fn open(config: &WorkspacesConfig) -> io::Result<Self> {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&config.dir)?;
        Ok(Self {
            root: std::fs::canonicalize(&config.dir)?,
        })
    }

    pub fn from_host_dir(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn locate_project_dir(&self, project: ProjectId) -> PathBuf {
        self.root.join(project.to_string())
    }

    pub fn locate_files_dir(&self, project: ProjectId) -> PathBuf {
        self.locate_project_dir(project).join(Self::FILES_DIR)
    }

    pub fn create_project_dirs(&self, project: ProjectId) -> io::Result<()> {
        let project_dir = self.locate_project_dir(project);
        std::fs::create_dir_all(project_dir.join(Self::STAGING_DIR))?;
        let files_dir = project_dir.join(Self::FILES_DIR);
        if !files_dir.is_dir() {
            std::fs::create_dir(&files_dir)?;
            std::fs::set_permissions(&files_dir, std::fs::Permissions::from_mode(Self::SHARED_DIR_MODE))?;
        }
        Ok(())
    }

    pub async fn ensure_project_dirs(&self, project: ProjectId) -> io::Result<()> {
        let workspaces = self.clone();
        Self::run_blocking(move || workspaces.create_project_dirs(project)).await
    }

    pub async fn remove_project_dirs(&self, project: ProjectId) -> io::Result<()> {
        let path = self.locate_project_dir(project);
        Self::run_blocking(move || match std::fs::remove_dir_all(path) {
            Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err),
            _ => Ok(()),
        })
        .await
    }

    async fn run_blocking(work: impl FnOnce() -> io::Result<()> + Send + 'static) -> io::Result<()> {
        tokio::task::spawn_blocking(work)
            .await
            .map_err(io::Error::other)?
    }
}
