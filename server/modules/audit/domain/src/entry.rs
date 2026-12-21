use chrono::{DateTime, Utc};
use shared_domain::{AuditEvent, ProjectId, UserId};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AuditEntryId(pub Uuid);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditEntry {
    id: AuditEntryId,
    occurred_at: DateTime<Utc>,
    actor: Option<UserId>,
    event: AuditEvent,
}

impl AuditEntry {
    pub fn new(
        id: AuditEntryId,
        occurred_at: DateTime<Utc>,
        actor: Option<UserId>,
        event: AuditEvent,
    ) -> Self {
        Self {
            id,
            occurred_at,
            actor,
            event,
        }
    }

    pub fn id(&self) -> AuditEntryId {
        self.id
    }

    pub fn occurred_at(&self) -> DateTime<Utc> {
        self.occurred_at
    }

    pub fn actor(&self) -> Option<UserId> {
        self.actor
    }

    pub fn event(&self) -> &AuditEvent {
        &self.event
    }

    pub fn list_project_ids(&self) -> Vec<ProjectId> {
        match &self.event {
            AuditEvent::ProjectCreated { project, .. }
            | AuditEvent::ProjectUpdated { project, .. }
            | AuditEvent::ProjectDeleted { project, .. }
            | AuditEvent::ProjectMemberAdded { project, .. }
            | AuditEvent::ProjectMemberRoleChanged { project, .. }
            | AuditEvent::ProjectMemberRemoved { project, .. }
            | AuditEvent::ProjectFileUploaded { project, .. }
            | AuditEvent::ProjectFileMoved { project, .. }
            | AuditEvent::ProjectFileRemoved { project, .. } => vec![*project],
            AuditEvent::ConversationCreated { project, .. }
            | AuditEvent::ConversationRenamed { project, .. }
            | AuditEvent::ConversationDeleted { project, .. } => project.iter().copied().collect(),
            AuditEvent::ConversationMoved { from, to, .. } => {
                let mut projects: Vec<_> = from.iter().chain(to).copied().collect();
                projects.dedup();
                projects
            }
        }
    }

    pub fn find_member(&self) -> Option<UserId> {
        match &self.event {
            AuditEvent::ProjectMemberAdded { member, .. }
            | AuditEvent::ProjectMemberRoleChanged { member, .. }
            | AuditEvent::ProjectMemberRemoved { member, .. } => Some(*member),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use shared_domain::{ConversationId, ProjectRole};

    use super::*;

    fn record(event: AuditEvent) -> AuditEntry {
        AuditEntry::new(
            AuditEntryId(Uuid::now_v7()),
            Utc::now(),
            Some(UserId::new()),
            event,
        )
    }

    #[test]
    fn a_move_belongs_to_both_projects_and_a_loose_conversation_to_none() {
        let conversation = ConversationId::new();
        let [from, to] = [ProjectId::new(), ProjectId::new()];

        let moved = record(AuditEvent::ConversationMoved {
            conversation,
            from: Some(from),
            to: Some(to),
        });
        assert_eq!(moved.list_project_ids(), vec![from, to]);

        let created = record(AuditEvent::ConversationCreated {
            conversation,
            project: None,
        });
        assert_eq!(created.list_project_ids(), Vec::new());
        assert_eq!(created.find_member(), None);
    }

    #[test]
    fn member_events_name_the_member() {
        let project = ProjectId::new();
        let member = UserId::new();
        let added = record(AuditEvent::ProjectMemberAdded {
            project,
            member,
            role: ProjectRole::Guest,
        });

        assert_eq!(added.list_project_ids(), vec![project]);
        assert_eq!(added.find_member(), Some(member));
    }
}
