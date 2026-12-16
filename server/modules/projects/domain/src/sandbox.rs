use crate::Project;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SandboxTarget {
    Running,
    Removed,
}

impl SandboxTarget {
    pub fn for_project(project: Option<&Project>) -> Self {
        match project {
            Some(_) => Self::Running,
            None => Self::Removed,
        }
    }
}
