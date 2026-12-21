use crate::{ConversationId, ConversationsOnProjectDelete, ProjectId, ProjectRole, UserId};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuditEvent {
    ProjectCreated {
        project: ProjectId,
        name: String,
    },
    ProjectUpdated {
        project: ProjectId,
        changes: Vec<ProjectChange>,
    },
    ProjectDeleted {
        project: ProjectId,
        name: String,
        conversations: ConversationsOnProjectDelete,
    },
    ProjectMemberAdded {
        project: ProjectId,
        member: UserId,
        role: ProjectRole,
    },
    ProjectMemberRoleChanged {
        project: ProjectId,
        member: UserId,
        old_role: ProjectRole,
        new_role: ProjectRole,
    },
    ProjectMemberRemoved {
        project: ProjectId,
        member: UserId,
        role: ProjectRole,
    },
    ConversationCreated {
        conversation: ConversationId,
        project: Option<ProjectId>,
    },
    ConversationRenamed {
        conversation: ConversationId,
        project: Option<ProjectId>,
        old_title: Option<String>,
        new_title: String,
    },
    ConversationDeleted {
        conversation: ConversationId,
        project: Option<ProjectId>,
        title: Option<String>,
    },
    ConversationMoved {
        conversation: ConversationId,
        from: Option<ProjectId>,
        to: Option<ProjectId>,
    },
    ProjectFileUploaded {
        project: ProjectId,
        path: String,
        size: u64,
    },
    ProjectFileMoved {
        project: ProjectId,
        from: String,
        to: String,
    },
    ProjectFileRemoved {
        project: ProjectId,
        path: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectChange {
    Name { old: String, new: String },
    Description { old: String, new: String },
    Instructions { old: String, new: String },
}
