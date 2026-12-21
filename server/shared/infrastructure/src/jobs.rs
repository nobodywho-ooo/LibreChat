use std::future::Future;
use std::sync::Arc;

use anyhow::Context;
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde::de::DeserializeOwned;
use shared_application::{Db, DbError, Tx};
use shared_domain::{
    AuditEvent, ConversationId, ConversationsOnProjectDelete, ProjectChange, ProjectId, ProjectRole, UserId,
};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use underway::{Queue, Task, Worker};
use uuid::Uuid;

pub trait JobPayload: Serialize + DeserializeOwned + Send + 'static {
    const QUEUE: &'static str;
}

pub struct JobQueue;

impl JobQueue {
    pub async fn enqueue<P: JobPayload>(tx: &mut Tx, payload: &P) -> Result<(), DbError> {
        let input =
            serde_json::to_value(payload).map_err(|err| DbError::from(sqlx::Error::Encode(err.into())))?;
        // Not through underway's `Queue`, which needs a pool to build. The columns left out
        // get the defaults underway writes for a task that keeps the default timeout,
        // retry policy and priority, as every task here does.
        sqlx::query!(
            "INSERT INTO underway.task (id, task_queue_name, input) VALUES ($1, $2, $3)",
            Uuid::now_v7(),
            P::QUEUE,
            input,
        )
        .execute(tx.conn())
        .await?;
        Ok(())
    }
}

pub struct JobWorkers {
    db: Db,
    shutdown: CancellationToken,
    running: JoinSet<Result<(), underway::worker::Error>>,
}

impl JobWorkers {
    pub fn new(db: &Db) -> Self {
        Self {
            db: db.clone(),
            shutdown: CancellationToken::new(),
            running: JoinSet::new(),
        }
    }

    pub fn spawn<T>(&mut self, task: T)
    where
        T: Task + Sync,
        T::Input: JobPayload,
    {
        let pool = self.db.pool().clone();
        let shutdown = self.shutdown.clone();
        self.running.spawn(async move {
            let queue = Queue::builder().name(T::Input::QUEUE).pool(pool).build().await?;
            let mut worker = Worker::new(Arc::new(queue), task);
            worker.set_shutdown_token(shutdown);
            worker.run().await
        });
    }

    pub async fn run_until(mut self, stop: impl Future<Output = ()>) -> anyhow::Result<()> {
        let failed = tokio::select! {
            () = stop => None,
            Some(stopped) = self.running.join_next() => Some(stopped),
        };
        self.shutdown.cancel();
        if let Some(stopped) = failed {
            stopped?.context("a job worker stopped")?;
        }
        while let Some(stopped) = self.running.join_next().await {
            stopped?.context("a job worker failed")?;
        }
        Ok(())
    }
}

// The jobs one module enqueues for another to run. Only their payloads are shared;
// each module keeps the handler for the jobs it receives.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectConversationsAction {
    Delete,
    Archive,
}

impl From<ConversationsOnProjectDelete> for ProjectConversationsAction {
    fn from(choice: ConversationsOnProjectDelete) -> Self {
        match choice {
            ConversationsOnProjectDelete::Delete => Self::Delete,
            ConversationsOnProjectDelete::Archive => Self::Archive,
        }
    }
}

impl From<ProjectConversationsAction> for ConversationsOnProjectDelete {
    fn from(action: ProjectConversationsAction) -> Self {
        match action {
            ProjectConversationsAction::Delete => Self::Delete,
            ProjectConversationsAction::Archive => Self::Archive,
        }
    }
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct RemoveProjectConversationsJob {
    pub project_id: Uuid,
    pub action: ProjectConversationsAction,
    pub on_behalf_of: Option<Uuid>,
}

impl JobPayload for RemoveProjectConversationsJob {
    const QUEUE: &'static str = "chat_remove_project_conversations";
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectRolePayload {
    Admin,
    Member,
    Guest,
}

impl From<ProjectRole> for ProjectRolePayload {
    fn from(role: ProjectRole) -> Self {
        match role {
            ProjectRole::Admin => Self::Admin,
            ProjectRole::Member => Self::Member,
            ProjectRole::Guest => Self::Guest,
        }
    }
}

impl From<ProjectRolePayload> for ProjectRole {
    fn from(role: ProjectRolePayload) -> Self {
        match role {
            ProjectRolePayload::Admin => Self::Admin,
            ProjectRolePayload::Member => Self::Member,
            ProjectRolePayload::Guest => Self::Guest,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(tag = "field", rename_all = "snake_case")]
pub enum ProjectChangePayload {
    Name { old: String, new: String },
    Description { old: String, new: String },
    Instructions { old: String, new: String },
}

impl From<ProjectChange> for ProjectChangePayload {
    fn from(change: ProjectChange) -> Self {
        match change {
            ProjectChange::Name { old, new } => Self::Name { old, new },
            ProjectChange::Description { old, new } => Self::Description { old, new },
            ProjectChange::Instructions { old, new } => Self::Instructions { old, new },
        }
    }
}

impl From<ProjectChangePayload> for ProjectChange {
    fn from(change: ProjectChangePayload) -> Self {
        match change {
            ProjectChangePayload::Name { old, new } => Self::Name { old, new },
            ProjectChangePayload::Description { old, new } => Self::Description { old, new },
            ProjectChangePayload::Instructions { old, new } => Self::Instructions { old, new },
        }
    }
}

// The tag names match the `audit_action` enum in Postgres.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum AuditEventPayload {
    ProjectCreated {
        project_id: Uuid,
        name: String,
    },
    ProjectUpdated {
        project_id: Uuid,
        changes: Vec<ProjectChangePayload>,
    },
    ProjectDeleted {
        project_id: Uuid,
        name: String,
        conversations: ProjectConversationsAction,
    },
    ProjectMemberAdded {
        project_id: Uuid,
        member_id: Uuid,
        role: ProjectRolePayload,
    },
    ProjectMemberRoleChanged {
        project_id: Uuid,
        member_id: Uuid,
        old_role: ProjectRolePayload,
        new_role: ProjectRolePayload,
    },
    ProjectMemberRemoved {
        project_id: Uuid,
        member_id: Uuid,
        role: ProjectRolePayload,
    },
    ConversationCreated {
        conversation_id: Uuid,
        project_id: Option<Uuid>,
    },
    ConversationRenamed {
        conversation_id: Uuid,
        project_id: Option<Uuid>,
        old_title: Option<String>,
        new_title: String,
    },
    ConversationDeleted {
        conversation_id: Uuid,
        project_id: Option<Uuid>,
        title: Option<String>,
    },
    ConversationMoved {
        conversation_id: Uuid,
        from_project_id: Option<Uuid>,
        to_project_id: Option<Uuid>,
    },
    ProjectFileUploaded {
        project_id: Uuid,
        path: String,
        size: u64,
    },
    ProjectFileMoved {
        project_id: Uuid,
        from: String,
        to: String,
    },
    ProjectFileRemoved {
        project_id: Uuid,
        path: String,
    },
}

impl From<AuditEvent> for AuditEventPayload {
    fn from(event: AuditEvent) -> Self {
        match event {
            AuditEvent::ProjectCreated { project, name } => Self::ProjectCreated {
                project_id: project.0,
                name,
            },
            AuditEvent::ProjectUpdated { project, changes } => Self::ProjectUpdated {
                project_id: project.0,
                changes: changes.into_iter().map(ProjectChangePayload::from).collect(),
            },
            AuditEvent::ProjectDeleted {
                project,
                name,
                conversations,
            } => Self::ProjectDeleted {
                project_id: project.0,
                name,
                conversations: conversations.into(),
            },
            AuditEvent::ProjectMemberAdded {
                project,
                member,
                role,
            } => Self::ProjectMemberAdded {
                project_id: project.0,
                member_id: member.0,
                role: role.into(),
            },
            AuditEvent::ProjectMemberRoleChanged {
                project,
                member,
                old_role,
                new_role,
            } => Self::ProjectMemberRoleChanged {
                project_id: project.0,
                member_id: member.0,
                old_role: old_role.into(),
                new_role: new_role.into(),
            },
            AuditEvent::ProjectMemberRemoved {
                project,
                member,
                role,
            } => Self::ProjectMemberRemoved {
                project_id: project.0,
                member_id: member.0,
                role: role.into(),
            },
            AuditEvent::ConversationCreated {
                conversation,
                project,
            } => Self::ConversationCreated {
                conversation_id: conversation.0,
                project_id: project.map(|p| p.0),
            },
            AuditEvent::ConversationRenamed {
                conversation,
                project,
                old_title,
                new_title,
            } => Self::ConversationRenamed {
                conversation_id: conversation.0,
                project_id: project.map(|p| p.0),
                old_title,
                new_title,
            },
            AuditEvent::ConversationDeleted {
                conversation,
                project,
                title,
            } => Self::ConversationDeleted {
                conversation_id: conversation.0,
                project_id: project.map(|p| p.0),
                title,
            },
            AuditEvent::ConversationMoved {
                conversation,
                from,
                to,
            } => Self::ConversationMoved {
                conversation_id: conversation.0,
                from_project_id: from.map(|p| p.0),
                to_project_id: to.map(|p| p.0),
            },
            AuditEvent::ProjectFileUploaded { project, path, size } => Self::ProjectFileUploaded {
                project_id: project.0,
                path,
                size,
            },
            AuditEvent::ProjectFileMoved { project, from, to } => Self::ProjectFileMoved {
                project_id: project.0,
                from,
                to,
            },
            AuditEvent::ProjectFileRemoved { project, path } => Self::ProjectFileRemoved {
                project_id: project.0,
                path,
            },
        }
    }
}

impl From<AuditEventPayload> for AuditEvent {
    fn from(payload: AuditEventPayload) -> Self {
        match payload {
            AuditEventPayload::ProjectCreated { project_id, name } => Self::ProjectCreated {
                project: ProjectId(project_id),
                name,
            },
            AuditEventPayload::ProjectUpdated { project_id, changes } => Self::ProjectUpdated {
                project: ProjectId(project_id),
                changes: changes.into_iter().map(ProjectChange::from).collect(),
            },
            AuditEventPayload::ProjectDeleted {
                project_id,
                name,
                conversations,
            } => Self::ProjectDeleted {
                project: ProjectId(project_id),
                name,
                conversations: conversations.into(),
            },
            AuditEventPayload::ProjectMemberAdded {
                project_id,
                member_id,
                role,
            } => Self::ProjectMemberAdded {
                project: ProjectId(project_id),
                member: UserId(member_id),
                role: role.into(),
            },
            AuditEventPayload::ProjectMemberRoleChanged {
                project_id,
                member_id,
                old_role,
                new_role,
            } => Self::ProjectMemberRoleChanged {
                project: ProjectId(project_id),
                member: UserId(member_id),
                old_role: old_role.into(),
                new_role: new_role.into(),
            },
            AuditEventPayload::ProjectMemberRemoved {
                project_id,
                member_id,
                role,
            } => Self::ProjectMemberRemoved {
                project: ProjectId(project_id),
                member: UserId(member_id),
                role: role.into(),
            },
            AuditEventPayload::ConversationCreated {
                conversation_id,
                project_id,
            } => Self::ConversationCreated {
                conversation: ConversationId(conversation_id),
                project: project_id.map(ProjectId),
            },
            AuditEventPayload::ConversationRenamed {
                conversation_id,
                project_id,
                old_title,
                new_title,
            } => Self::ConversationRenamed {
                conversation: ConversationId(conversation_id),
                project: project_id.map(ProjectId),
                old_title,
                new_title,
            },
            AuditEventPayload::ConversationDeleted {
                conversation_id,
                project_id,
                title,
            } => Self::ConversationDeleted {
                conversation: ConversationId(conversation_id),
                project: project_id.map(ProjectId),
                title,
            },
            AuditEventPayload::ConversationMoved {
                conversation_id,
                from_project_id,
                to_project_id,
            } => Self::ConversationMoved {
                conversation: ConversationId(conversation_id),
                from: from_project_id.map(ProjectId),
                to: to_project_id.map(ProjectId),
            },
            AuditEventPayload::ProjectFileUploaded {
                project_id,
                path,
                size,
            } => Self::ProjectFileUploaded {
                project: ProjectId(project_id),
                path,
                size,
            },
            AuditEventPayload::ProjectFileMoved { project_id, from, to } => Self::ProjectFileMoved {
                project: ProjectId(project_id),
                from,
                to,
            },
            AuditEventPayload::ProjectFileRemoved { project_id, path } => Self::ProjectFileRemoved {
                project: ProjectId(project_id),
                path,
            },
        }
    }
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct RecordAuditEntryJob {
    pub entry_id: Uuid,
    pub occurred_at: DateTime<Utc>,
    pub on_behalf_of: Option<Uuid>,
    pub event: AuditEventPayload,
}

impl JobPayload for RecordAuditEntryJob {
    const QUEUE: &'static str = "audit_record_entry";
}

impl RecordAuditEntryJob {
    pub fn new(on_behalf_of: Option<UserId>, event: AuditEvent) -> Self {
        // The id and time are fixed here, so a retried job records the same entry once,
        // at the time of the action.
        Self {
            entry_id: Uuid::now_v7(),
            occurred_at: Utc::now(),
            on_behalf_of: on_behalf_of.map(|user| user.0),
            event: event.into(),
        }
    }
}
