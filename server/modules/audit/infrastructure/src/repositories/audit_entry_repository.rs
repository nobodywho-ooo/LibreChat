use audit_application::{AuditEntryRepository, AuditEntryView, AuditUserView};
use audit_domain::{AuditEntry, AuditEntryId};
use chrono::{DateTime, Utc};
use shared_application::{DbError, PageCursor, Tx};
use shared_domain::{AuditEvent, ProjectId, ProjectRole, UserId};
use shared_infrastructure::AuditEventPayload;
use uuid::Uuid;

#[derive(Clone, Copy, Default)]
pub struct PgAuditEntryRepository;

#[derive(Debug, Clone, Copy, sqlx::Type)]
#[sqlx(type_name = "audit_action", rename_all = "snake_case")]
enum ActionRow {
    ProjectCreated,
    ProjectUpdated,
    ProjectDeleted,
    ProjectMemberAdded,
    ProjectMemberRoleChanged,
    ProjectMemberRemoved,
    ConversationCreated,
    ConversationRenamed,
    ConversationDeleted,
    ConversationMoved,
    ProjectFileUploaded,
    ProjectFileMoved,
    ProjectFileRemoved,
}

impl From<&AuditEvent> for ActionRow {
    fn from(event: &AuditEvent) -> Self {
        match event {
            AuditEvent::ProjectCreated { .. } => Self::ProjectCreated,
            AuditEvent::ProjectUpdated { .. } => Self::ProjectUpdated,
            AuditEvent::ProjectDeleted { .. } => Self::ProjectDeleted,
            AuditEvent::ProjectMemberAdded { .. } => Self::ProjectMemberAdded,
            AuditEvent::ProjectMemberRoleChanged { .. } => Self::ProjectMemberRoleChanged,
            AuditEvent::ProjectMemberRemoved { .. } => Self::ProjectMemberRemoved,
            AuditEvent::ConversationCreated { .. } => Self::ConversationCreated,
            AuditEvent::ConversationRenamed { .. } => Self::ConversationRenamed,
            AuditEvent::ConversationDeleted { .. } => Self::ConversationDeleted,
            AuditEvent::ConversationMoved { .. } => Self::ConversationMoved,
            AuditEvent::ProjectFileUploaded { .. } => Self::ProjectFileUploaded,
            AuditEvent::ProjectFileMoved { .. } => Self::ProjectFileMoved,
            AuditEvent::ProjectFileRemoved { .. } => Self::ProjectFileRemoved,
        }
    }
}

#[derive(Debug, Clone, Copy, sqlx::Type)]
#[sqlx(type_name = "project_role", rename_all = "snake_case")]
enum RoleRow {
    Admin,
    Member,
    Guest,
}

impl From<RoleRow> for ProjectRole {
    fn from(role: RoleRow) -> Self {
        match role {
            RoleRow::Admin => Self::Admin,
            RoleRow::Member => Self::Member,
            RoleRow::Guest => Self::Guest,
        }
    }
}

struct EntryRow {
    id: Uuid,
    occurred_at: DateTime<Utc>,
    details: serde_json::Value,
    actor_id: Option<Uuid>,
    actor_name: Option<String>,
    actor_email: Option<String>,
    member_id: Option<Uuid>,
    member_name: Option<String>,
    member_email: Option<String>,
}

impl EntryRow {
    fn into_view(self) -> Result<AuditEntryView, DbError> {
        let payload: AuditEventPayload = serde_json::from_value(self.details)
            .map_err(|err| DbError::from(sqlx::Error::Decode(err.into())))?;
        Ok(AuditEntryView {
            id: AuditEntryId(self.id),
            occurred_at: self.occurred_at,
            actor: PgAuditEntryRepository::restore_user(self.actor_id, self.actor_name, self.actor_email),
            member: PgAuditEntryRepository::restore_user(self.member_id, self.member_name, self.member_email),
            event: payload.into(),
        })
    }
}

impl AuditEntryRepository for PgAuditEntryRepository {
    async fn insert_if_absent(&self, tx: &mut Tx, entry: &AuditEntry) -> Result<(), DbError> {
        let details = serde_json::to_value(AuditEventPayload::from(entry.event().clone()))
            .map_err(|err| DbError::from(sqlx::Error::Encode(err.into())))?;
        let project_ids: Vec<Uuid> = entry.list_project_ids().into_iter().map(|p| p.0).collect();
        sqlx::query!(
            "INSERT INTO audit_entries
                 (id, occurred_at, actor_user_id, action, member_user_id, project_ids, details)
             VALUES ($1, $2, $3, $4, $5, $6, $7)
             ON CONFLICT (id) DO NOTHING",
            entry.id().0,
            entry.occurred_at(),
            entry.actor().map(|user| user.0),
            ActionRow::from(entry.event()) as ActionRow,
            entry.find_member().map(|user| user.0),
            &project_ids,
            details,
        )
        .execute(tx.conn())
        .await?;
        Ok(())
    }

    async fn find_project_role(
        &self,
        tx: &mut Tx,
        project: ProjectId,
        user: UserId,
    ) -> Result<Option<ProjectRole>, DbError> {
        let role = sqlx::query_scalar!(
            r#"SELECT role AS "role: RoleRow" FROM project_members WHERE project_id = $1 AND user_id = $2"#,
            project.0,
            user.0,
        )
        .fetch_optional(tx.conn())
        .await?;
        Ok(role.map(ProjectRole::from))
    }

    async fn list_by_project(
        &self,
        tx: &mut Tx,
        project: ProjectId,
        after: Option<PageCursor>,
        limit: u32,
    ) -> Result<Vec<AuditEntryView>, DbError> {
        let rows = sqlx::query_as!(
            EntryRow,
            r#"SELECT e.id, e.occurred_at, e.details,
                      a.id AS "actor_id?", a.name AS "actor_name?", a.email AS "actor_email?",
                      m.id AS "member_id?", m.name AS "member_name?", m.email AS "member_email?"
               FROM audit_entries e
               LEFT JOIN users a ON a.id = e.actor_user_id
               LEFT JOIN users m ON m.id = e.member_user_id
               WHERE e.project_ids @> ARRAY[$1::uuid]
                 AND ($2::timestamptz IS NULL OR (e.occurred_at, e.id) < ($2, $3::uuid))
               ORDER BY e.occurred_at DESC, e.id DESC
               LIMIT $4"#,
            project.0,
            after.map(|c| c.at),
            after.map(|c| c.id),
            i64::from(limit),
        )
        .fetch_all(tx.conn())
        .await?;
        rows.into_iter().map(EntryRow::into_view).collect()
    }
}

impl PgAuditEntryRepository {
    fn restore_user(id: Option<Uuid>, name: Option<String>, email: Option<String>) -> Option<AuditUserView> {
        Some(AuditUserView {
            id: UserId(id?),
            name: name?,
            email: email?,
        })
    }
}
