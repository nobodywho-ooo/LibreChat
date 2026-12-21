use std::cmp::Ordering;
use std::fs::File;
use std::io;
use std::os::fd::AsFd;
use std::os::unix::fs::PermissionsExt as _;

use cap_std::ambient_authority;
use cap_std::fs::{
    Dir, FileType, Metadata, MetadataExt, OpenOptions, OpenOptionsExt, Permissions, PermissionsExt,
};
use files_application::ProjectWorkspaceError;
use files_domain::{
    FolderSize, WorkspaceEntry, WorkspaceEntryKind, WorkspaceListing, WorkspaceOwner, WorkspacePath,
};
use rustix::fs::XattrFlags;
use shared_domain::{ProjectId, UserId};
use shared_infrastructure::SandboxWorkspaces;
use uuid::Uuid;

pub(crate) struct ProjectDirectory {
    files: Dir,
    staging: Dir,
    members_uid: u32,
}

pub(crate) struct StagedUpload {
    staging: Dir,
    name: String,
}

impl Drop for StagedUpload {
    fn drop(&mut self) {
        let _ = self.staging.remove_file(&self.name);
    }
}

impl ProjectDirectory {
    const MAX_LISTED_ENTRIES: usize = 5000;
    const MAX_MEASURED_ENTRIES: usize = 100_000;
    const AUTHOR_ATTRIBUTE: &str = "user.librechat.created_by";

    pub(crate) fn open(
        workspaces: &SandboxWorkspaces,
        project: ProjectId,
    ) -> Result<Self, ProjectWorkspaceError> {
        workspaces.create_project_dirs(project).map_err(Self::classify)?;
        let project_dir = Dir::open_ambient_dir(workspaces.locate_project_dir(project), ambient_authority())
            .map_err(Self::classify)?;
        let files = project_dir
            .open_dir(SandboxWorkspaces::FILES_DIR)
            .map_err(Self::classify)?;
        let members_uid = files.dir_metadata().map_err(Self::classify)?.uid();
        Ok(Self {
            files,
            staging: project_dir
                .open_dir(SandboxWorkspaces::STAGING_DIR)
                .map_err(Self::classify)?,
            members_uid,
        })
    }

    pub(crate) fn list_entries(
        &self,
        dir: Option<&WorkspacePath>,
    ) -> Result<WorkspaceListing, ProjectWorkspaceError> {
        match dir {
            None => self.read_entries(&self.files, None),
            Some(dir) => {
                let opened = self.files.open_dir(dir.as_str()).map_err(Self::classify)?;
                self.read_entries(&opened, Some(dir))
            }
        }
    }

    pub(crate) fn open_file(&self, path: &WorkspacePath) -> Result<(File, u64), ProjectWorkspaceError> {
        let mut options = OpenOptions::new();
        options.read(true).custom_flags(libc::O_NONBLOCK);
        let file = self
            .files
            .open_with(path.as_str(), &options)
            .map_err(Self::classify)?;
        let metadata = file.metadata().map_err(Self::classify)?;
        if !metadata.is_file() {
            return Err(ProjectWorkspaceError::NotAFile);
        }
        Ok((file.into_std(), metadata.len()))
    }

    pub(crate) fn stage_upload(
        &self,
        path: &WorkspacePath,
        author: UserId,
    ) -> Result<(StagedUpload, File), ProjectWorkspaceError> {
        self.check_parent(path)?;
        let name = format!("{}.part", Uuid::now_v7());
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        let file = self.staging.open_with(&name, &options).map_err(Self::classify)?;
        let staged = StagedUpload {
            staging: self.staging.try_clone().map_err(Self::classify)?,
            name,
        };
        let file = file.into_std();
        file.set_permissions(std::fs::Permissions::from_mode(SandboxWorkspaces::USER_FILE_MODE))
            .map_err(Self::classify)?;
        Self::write_author(&file, author);
        Ok((staged, file))
    }

    pub(crate) fn place_upload(
        &self,
        staged: StagedUpload,
        path: &WorkspacePath,
        overwrite: bool,
    ) -> Result<WorkspaceEntry, ProjectWorkspaceError> {
        let placed = if overwrite {
            staged.staging.rename(&staged.name, &self.files, path.as_str())
        } else {
            staged.staging.hard_link(&staged.name, &self.files, path.as_str())
        };
        placed.map_err(Self::classify)?;
        drop(staged);
        self.describe_path(path)
    }

    pub(crate) fn create_directory(
        &self,
        path: &WorkspacePath,
        author: UserId,
    ) -> Result<WorkspaceEntry, ProjectWorkspaceError> {
        self.check_parent(path)?;
        self.files.create_dir(path.as_str()).map_err(Self::classify)?;
        if let Ok(created) = self.files.open_dir(path.as_str()) {
            Self::write_author(&created, author);
        }
        self.files
            .set_permissions(
                path.as_str(),
                Permissions::from_mode(SandboxWorkspaces::SHARED_DIR_MODE),
            )
            .map_err(Self::classify)?;
        self.describe_path(path)
    }

    pub(crate) fn move_entry(
        &self,
        from: &WorkspacePath,
        to: &WorkspacePath,
    ) -> Result<WorkspaceEntry, ProjectWorkspaceError> {
        self.files
            .symlink_metadata(from.as_str())
            .map_err(Self::classify)?;
        match self.files.symlink_metadata(to.as_str()) {
            Ok(_) => return Err(ProjectWorkspaceError::AlreadyExists),
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => return Err(Self::classify(err)),
        }
        self.check_parent(to)?;
        self.files
            .rename(from.as_str(), &self.files, to.as_str())
            .map_err(Self::classify)?;
        self.describe_path(to)
    }

    pub(crate) fn remove_entry(&self, path: &WorkspacePath) -> Result<(), ProjectWorkspaceError> {
        let metadata = self
            .files
            .symlink_metadata(path.as_str())
            .map_err(Self::classify)?;
        if metadata.is_dir() {
            self.files.remove_dir_all(path.as_str()).map_err(Self::classify)
        } else {
            self.files.remove_file(path.as_str()).map_err(Self::classify)
        }
    }

    pub(crate) fn measure_folders(
        &self,
        dir: Option<&WorkspacePath>,
    ) -> Result<Vec<FolderSize>, ProjectWorkspaceError> {
        let opened;
        let parent = match dir {
            None => &self.files,
            Some(dir) => {
                opened = self.files.open_dir(dir.as_str()).map_err(Self::classify)?;
                &opened
            }
        };
        let mut budget = Self::MAX_MEASURED_ENTRIES;
        let mut sizes = Vec::new();
        for entry in parent.entries().map_err(Self::classify)? {
            let entry = entry.map_err(Self::classify)?;
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                continue;
            }
            let path = match dir {
                Some(dir) => dir.join(&name),
                None => WorkspacePath::parse(&name),
            };
            let (Ok(path), Ok(folder)) = (path, parent.open_dir(&name)) else {
                continue;
            };
            let (bytes, complete) = Self::sum_sizes(folder, &mut budget);
            sizes.push(FolderSize {
                path,
                bytes,
                complete,
            });
        }
        Ok(sizes)
    }

    fn sum_sizes(folder: Dir, budget: &mut usize) -> (u64, bool) {
        let mut bytes = 0;
        let mut pending = vec![folder];
        while let Some(dir) = pending.pop() {
            let Ok(entries) = dir.entries() else {
                continue;
            };
            for entry in entries.flatten() {
                if *budget == 0 {
                    return (bytes, false);
                }
                *budget -= 1;
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                if kind.is_dir() {
                    if let Ok(child) = entry.open_dir() {
                        pending.push(child);
                    }
                } else if kind.is_file() {
                    bytes += entry.metadata().map_or(0, |metadata| metadata.len());
                }
            }
        }
        (bytes, true)
    }

    fn read_entries(
        &self,
        dir: &Dir,
        parent: Option<&WorkspacePath>,
    ) -> Result<WorkspaceListing, ProjectWorkspaceError> {
        let folder = self.find_owner(&dir.dir_metadata().map_err(Self::classify)?);
        let mut entries = Vec::new();
        let mut truncated = false;
        for entry in dir.entries().map_err(Self::classify)? {
            let entry = entry.map_err(Self::classify)?;
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let path = match parent {
                Some(parent) => parent.join(&name),
                None => WorkspacePath::parse(&name),
            };
            let (Ok(path), Ok(file_type), Ok(metadata)) = (path, entry.file_type(), entry.metadata()) else {
                continue;
            };
            if entries.len() == Self::MAX_LISTED_ENTRIES {
                truncated = true;
                break;
            }
            let created_by = self.read_entry_author(dir, &name, file_type, &metadata);
            entries.push(self.describe(path, file_type, &metadata, created_by));
        }
        entries.sort_by(Self::compare_entries);
        Ok(WorkspaceListing {
            entries,
            truncated,
            protects_uploads: folder == WorkspaceOwner::Members,
        })
    }

    fn check_parent(&self, path: &WorkspacePath) -> Result<(), ProjectWorkspaceError> {
        let Some(parent) = path.parent() else {
            return Ok(());
        };
        match self.files.metadata(parent.as_str()) {
            Ok(metadata) if metadata.is_dir() => Ok(()),
            Ok(_) => Err(ProjectWorkspaceError::NotADirectory),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Err(ProjectWorkspaceError::MissingParent),
            Err(err) => Err(Self::classify(err)),
        }
    }

    fn describe_path(&self, path: &WorkspacePath) -> Result<WorkspaceEntry, ProjectWorkspaceError> {
        let metadata = self
            .files
            .symlink_metadata(path.as_str())
            .map_err(Self::classify)?;
        let created_by = self.read_entry_author(&self.files, path.as_str(), metadata.file_type(), &metadata);
        Ok(self.describe(path.clone(), metadata.file_type(), &metadata, created_by))
    }

    fn describe(
        &self,
        path: WorkspacePath,
        file_type: FileType,
        metadata: &Metadata,
        created_by: Option<UserId>,
    ) -> WorkspaceEntry {
        let kind = if file_type.is_dir() {
            WorkspaceEntryKind::Directory
        } else if file_type.is_file() {
            WorkspaceEntryKind::File
        } else if file_type.is_symlink() {
            WorkspaceEntryKind::Symlink
        } else {
            WorkspaceEntryKind::Other
        };
        WorkspaceEntry {
            path,
            kind,
            size: if kind == WorkspaceEntryKind::File {
                metadata.len()
            } else {
                0
            },
            modified_at: metadata.modified().ok().map(|time| time.into_std()),
            owner: self.find_owner(metadata),
            created_by,
        }
    }

    fn read_entry_author(
        &self,
        dir: &Dir,
        name: &str,
        file_type: FileType,
        metadata: &Metadata,
    ) -> Option<UserId> {
        if self.find_owner(metadata) != WorkspaceOwner::Members {
            return None;
        }
        if file_type.is_dir() {
            Self::read_author(&dir.open_dir(name).ok()?)
        } else if file_type.is_file() {
            let mut options = OpenOptions::new();
            options
                .read(true)
                .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW);
            Self::read_author(&dir.open_with(name, &options).ok()?)
        } else {
            None
        }
    }

    fn read_author(fd: impl AsFd) -> Option<UserId> {
        let mut value = [0u8; 64];
        let len = rustix::fs::fgetxattr(fd, Self::AUTHOR_ATTRIBUTE, &mut value).ok()?;
        let text = std::str::from_utf8(value.get(..len)?).ok()?;
        Uuid::parse_str(text).ok().map(UserId)
    }

    fn write_author(fd: impl AsFd, author: UserId) {
        let value = author.0.to_string();
        if let Err(err) =
            rustix::fs::fsetxattr(fd, Self::AUTHOR_ATTRIBUTE, value.as_bytes(), XattrFlags::empty())
        {
            tracing::warn!(error = %err, "recording a workspace entry's author failed");
        }
    }

    fn find_owner(&self, metadata: &Metadata) -> WorkspaceOwner {
        if metadata.uid() == self.members_uid {
            WorkspaceOwner::Members
        } else {
            WorkspaceOwner::Agent
        }
    }

    fn compare_entries(a: &WorkspaceEntry, b: &WorkspaceEntry) -> Ordering {
        let is_dir = |entry: &WorkspaceEntry| entry.kind == WorkspaceEntryKind::Directory;
        is_dir(b)
            .cmp(&is_dir(a))
            .then_with(|| a.path.file_name().cmp(b.path.file_name()))
    }

    fn classify(err: io::Error) -> ProjectWorkspaceError {
        match err.kind() {
            io::ErrorKind::NotFound => ProjectWorkspaceError::NotFound,
            io::ErrorKind::AlreadyExists | io::ErrorKind::DirectoryNotEmpty => {
                ProjectWorkspaceError::AlreadyExists
            }
            io::ErrorKind::NotADirectory => ProjectWorkspaceError::NotADirectory,
            io::ErrorKind::IsADirectory => ProjectWorkspaceError::NotAFile,
            io::ErrorKind::InvalidInput => ProjectWorkspaceError::InvalidMove,
            io::ErrorKind::PermissionDenied => {
                tracing::warn!(error = %err, "workspace access refused");
                ProjectWorkspaceError::NotFound
            }
            _ => ProjectWorkspaceError::Unavailable(err.to_string()),
        }
    }
}
