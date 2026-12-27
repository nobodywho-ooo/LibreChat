use std::fmt;
use std::time::SystemTime;

use shared_domain::UserId;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum WorkspacePathError {
    #[error("the path is empty")]
    Empty,
    #[error("the path has an empty, `.`, `..` or NUL component")]
    Invalid,
    #[error("the path or one of its components is too long")]
    TooLong,
    #[error("the path is nested too deeply")]
    TooDeep,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct WorkspacePath(String);

impl WorkspacePath {
    const MAX_LEN: usize = 1024;
    const MAX_COMPONENT_LEN: usize = 255;
    const MAX_DEPTH: usize = 32;

    pub fn parse(raw: &str) -> Result<Self, WorkspacePathError> {
        let trimmed = raw.trim_matches('/');
        if trimmed.is_empty() {
            return Err(WorkspacePathError::Empty);
        }
        if trimmed.len() > Self::MAX_LEN {
            return Err(WorkspacePathError::TooLong);
        }
        let mut depth = 0;
        for component in trimmed.split('/') {
            depth += 1;
            if component.is_empty() || component == "." || component == ".." || component.contains('\0') {
                return Err(WorkspacePathError::Invalid);
            }
            if component.len() > Self::MAX_COMPONENT_LEN {
                return Err(WorkspacePathError::TooLong);
            }
        }
        if depth > Self::MAX_DEPTH {
            return Err(WorkspacePathError::TooDeep);
        }
        Ok(Self(trimmed.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn file_name(&self) -> &str {
        self.0.rsplit('/').next().unwrap_or(&self.0)
    }

    pub fn parent(&self) -> Option<Self> {
        self.0.rsplit_once('/').map(|(parent, _)| Self(parent.to_owned()))
    }

    pub fn join(&self, name: &str) -> Result<Self, WorkspacePathError> {
        Self::parse(&format!("{}/{name}", self.0))
    }
}

impl fmt::Display for WorkspacePath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceEntryKind {
    File,
    Directory,
    Symlink,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceOwner {
    Members,
    Agent,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceEntry {
    pub path: WorkspacePath,
    pub kind: WorkspaceEntryKind,
    pub size: u64,
    pub modified_at: Option<SystemTime>,
    pub owner: WorkspaceOwner,
    pub created_by: Option<UserId>,
}

impl WorkspaceEntry {
    // Dot-entries are machinery, such as a harness's checkpoints, not files members keep.
    pub fn is_hidden(&self) -> bool {
        self.path
            .as_str()
            .rsplit('/')
            .next()
            .is_some_and(|name| name.starts_with('.'))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceListing {
    pub entries: Vec<WorkspaceEntry>,
    pub truncated: bool,
    pub protects_uploads: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderSize {
    pub path: WorkspacePath,
    pub bytes: u64,
    pub complete: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_normalized_relative_paths() {
        assert_eq!(WorkspacePath::parse("/a/b.txt/").unwrap().as_str(), "a/b.txt");
        assert_eq!(WorkspacePath::parse("a b/c d").unwrap().as_str(), "a b/c d");
        assert_eq!(WorkspacePath::parse("/"), Err(WorkspacePathError::Empty));
        assert_eq!(WorkspacePath::parse(""), Err(WorkspacePathError::Empty));
        for invalid in ["a//b", "a/../b", "..", "./a", "a/\0"] {
            assert_eq!(
                WorkspacePath::parse(invalid),
                Err(WorkspacePathError::Invalid),
                "{invalid}"
            );
        }
        assert_eq!(
            WorkspacePath::parse(&"x".repeat(256)),
            Err(WorkspacePathError::TooLong)
        );
        assert_eq!(
            WorkspacePath::parse(&"a/".repeat(33)),
            Err(WorkspacePathError::TooDeep)
        );
    }

    #[test]
    fn a_path_knows_its_parts() {
        let path = WorkspacePath::parse("reports/q3/report.pdf").unwrap();
        assert_eq!(path.file_name(), "report.pdf");
        assert_eq!(path.parent().unwrap().as_str(), "reports/q3");
        assert_eq!(WorkspacePath::parse("a").unwrap().parent(), None);
        assert_eq!(
            WorkspacePath::parse("a").unwrap().join("b").unwrap().as_str(),
            "a/b"
        );
    }
}
