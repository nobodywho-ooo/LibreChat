use audit_application::{AuditEntryView, AuditUserView};
use chrono::{DateTime, Utc};
use serde::Serialize;
use shared_application::Page;
use shared_domain::{AuditEvent, ProjectId};
use shared_infrastructure::{
    PageToken, ProjectChangePayload, ProjectConversationsAction, ProjectRolePayload,
};

#[derive(Serialize)]
struct UserJson {
    id: String,
    name: String,
    email: String,
}

impl From<AuditUserView> for UserJson {
    fn from(user: AuditUserView) -> Self {
        Self {
            id: user.id.to_string(),
            name: user.name,
            email: user.email,
        }
    }
}

#[derive(Serialize)]
#[serde(tag = "action", rename_all = "snake_case", rename_all_fields = "camelCase")]
enum EventJson {
    ProjectCreated {
        project_id: String,
        name: String,
    },
    ProjectUpdated {
        project_id: String,
        changes: Vec<ProjectChangePayload>,
    },
    ProjectDeleted {
        project_id: String,
        name: String,
        conversations: ProjectConversationsAction,
    },
    ProjectMemberAdded {
        project_id: String,
        member: Option<UserJson>,
        role: ProjectRolePayload,
    },
    ProjectMemberRoleChanged {
        project_id: String,
        member: Option<UserJson>,
        old_role: ProjectRolePayload,
        new_role: ProjectRolePayload,
    },
    ProjectMemberRemoved {
        project_id: String,
        member: Option<UserJson>,
        role: ProjectRolePayload,
    },
    ConversationCreated {
        conversation_id: String,
        project_id: Option<String>,
    },
    ConversationRenamed {
        conversation_id: String,
        project_id: Option<String>,
        old_title: Option<String>,
        new_title: String,
    },
    ConversationDeleted {
        conversation_id: String,
        project_id: Option<String>,
        title: Option<String>,
    },
    ConversationMoved {
        conversation_id: String,
        from_project_id: Option<String>,
        to_project_id: Option<String>,
    },
    ProjectFileUploaded {
        project_id: String,
        path: String,
        size: u64,
    },
    ProjectFileMoved {
        project_id: String,
        from: String,
        to: String,
    },
    ProjectFileRemoved {
        project_id: String,
        path: String,
    },
}

impl EventJson {
    fn from_event(event: AuditEvent, member: Option<AuditUserView>) -> Self {
        let member = member.map(UserJson::from);
        let format_project = |project: Option<ProjectId>| project.map(|p| p.to_string());
        match event {
            AuditEvent::ProjectCreated { project, name } => Self::ProjectCreated {
                project_id: project.to_string(),
                name,
            },
            AuditEvent::ProjectUpdated { project, changes } => Self::ProjectUpdated {
                project_id: project.to_string(),
                changes: changes.into_iter().map(ProjectChangePayload::from).collect(),
            },
            AuditEvent::ProjectDeleted {
                project,
                name,
                conversations,
            } => Self::ProjectDeleted {
                project_id: project.to_string(),
                name,
                conversations: conversations.into(),
            },
            AuditEvent::ProjectMemberAdded { project, role, .. } => Self::ProjectMemberAdded {
                project_id: project.to_string(),
                member,
                role: role.into(),
            },
            AuditEvent::ProjectMemberRoleChanged {
                project,
                old_role,
                new_role,
                ..
            } => Self::ProjectMemberRoleChanged {
                project_id: project.to_string(),
                member,
                old_role: old_role.into(),
                new_role: new_role.into(),
            },
            AuditEvent::ProjectMemberRemoved { project, role, .. } => Self::ProjectMemberRemoved {
                project_id: project.to_string(),
                member,
                role: role.into(),
            },
            AuditEvent::ConversationCreated {
                conversation,
                project,
            } => Self::ConversationCreated {
                conversation_id: conversation.to_string(),
                project_id: format_project(project),
            },
            AuditEvent::ConversationRenamed {
                conversation,
                project,
                old_title,
                new_title,
            } => Self::ConversationRenamed {
                conversation_id: conversation.to_string(),
                project_id: format_project(project),
                old_title,
                new_title,
            },
            AuditEvent::ConversationDeleted {
                conversation,
                project,
                title,
            } => Self::ConversationDeleted {
                conversation_id: conversation.to_string(),
                project_id: format_project(project),
                title,
            },
            AuditEvent::ConversationMoved {
                conversation,
                from,
                to,
            } => Self::ConversationMoved {
                conversation_id: conversation.to_string(),
                from_project_id: format_project(from),
                to_project_id: format_project(to),
            },
            AuditEvent::ProjectFileUploaded { project, path, size } => Self::ProjectFileUploaded {
                project_id: project.to_string(),
                path,
                size,
            },
            AuditEvent::ProjectFileMoved { project, from, to } => Self::ProjectFileMoved {
                project_id: project.to_string(),
                from,
                to,
            },
            AuditEvent::ProjectFileRemoved { project, path } => Self::ProjectFileRemoved {
                project_id: project.to_string(),
                path,
            },
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct EntryJson {
    id: String,
    occurred_at: DateTime<Utc>,
    actor: Option<UserJson>,
    #[serde(flatten)]
    event: EventJson,
}

impl From<AuditEntryView> for EntryJson {
    fn from(view: AuditEntryView) -> Self {
        Self {
            id: view.id.0.to_string(),
            occurred_at: view.occurred_at,
            actor: view.actor.map(UserJson::from),
            event: EventJson::from_event(view.event, view.member),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AuditPageJson {
    entries: Vec<EntryJson>,
    next_cursor: Option<String>,
}

impl AuditPageJson {
    pub(crate) fn new(page: Page<AuditEntryView>) -> Self {
        Self {
            entries: page.items.into_iter().map(EntryJson::from).collect(),
            next_cursor: page.next.map(PageToken::encode),
        }
    }
}
