use std::collections::BTreeSet;

use chat_application::{ConversationRepository, ConversationView, ProjectBrief, ProjectFilter};
use chat_domain::{Conversation, ConversationId, HarnessState, ProjectAccess, Title};

use super::StatusRow;
use chrono::{DateTime, Utc};
use shared_application::{DbError, PageCursor, Tx};
use shared_domain::{ProjectId, UserId};
use uuid::Uuid;

#[derive(Clone, Copy, Default)]
pub struct PgConversationRepository;

struct ConversationRow {
    id: Uuid,
    created_by_user_id: Uuid,
    title: Option<String>,
}

struct ViewRow {
    id: Uuid,
    title: Option<String>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    last_message_at: DateTime<Utc>,
    project_id: Option<Uuid>,
    harness: Option<StatusRow>,
}

impl From<ViewRow> for ConversationView {
    fn from(row: ViewRow) -> Self {
        Self {
            id: ConversationId(row.id),
            title: row.title,
            created_at: row.created_at,
            updated_at: row.updated_at,
            last_message_at: row.last_message_at,
            project: row.project_id.map(ProjectId),
            harness: row.harness.map(HarnessState::from),
        }
    }
}

impl ConversationRepository for PgConversationRepository {
    async fn find(&self, tx: &mut Tx, id: ConversationId) -> Result<Option<Conversation>, DbError> {
        let row = sqlx::query_as!(
            ConversationRow,
            "SELECT id, created_by_user_id, title FROM conversations WHERE id = $1",
            id.0
        )
        .fetch_optional(tx.conn())
        .await?;
        PgConversationRepository::load_participants(tx, row).await
    }

    async fn find_for_update(
        &self,
        tx: &mut Tx,
        id: ConversationId,
    ) -> Result<Option<Conversation>, DbError> {
        let row = sqlx::query_as!(
            ConversationRow,
            "SELECT id, created_by_user_id, title FROM conversations WHERE id = $1 FOR UPDATE",
            id.0
        )
        .fetch_optional(tx.conn())
        .await?;
        PgConversationRepository::load_participants(tx, row).await
    }

    async fn insert(&self, tx: &mut Tx, conversation: &Conversation) -> Result<(), DbError> {
        sqlx::query!(
            "INSERT INTO conversations (id, created_by_user_id, title) VALUES ($1, $2, $3)",
            conversation.id().0,
            conversation.created_by().0,
            conversation.title().map(Title::as_str),
        )
        .execute(tx.conn())
        .await?;
        let participants: Vec<Uuid> = conversation.participants().map(|u| u.0).collect();
        sqlx::query!(
            "INSERT INTO conversation_participants (conversation_id, user_id)
             SELECT $1, unnest($2::uuid[])",
            conversation.id().0,
            &participants,
        )
        .execute(tx.conn())
        .await?;
        Ok(())
    }

    async fn save_title(&self, tx: &mut Tx, conversation: &Conversation) -> Result<(), DbError> {
        sqlx::query!(
            "UPDATE conversations SET title = $2 WHERE id = $1",
            conversation.id().0,
            conversation.title().map(Title::as_str),
        )
        .execute(tx.conn())
        .await?;
        Ok(())
    }

    async fn set_title_if_missing(
        &self,
        tx: &mut Tx,
        id: ConversationId,
        title: &Title,
    ) -> Result<bool, DbError> {
        let result = sqlx::query!(
            "UPDATE conversations SET title = $2 WHERE id = $1 AND title IS NULL",
            id.0,
            title.as_str(),
        )
        .execute(tx.conn())
        .await?;
        Ok(result.rows_affected() == 1)
    }

    async fn update_last_message_at(&self, tx: &mut Tx, id: ConversationId) -> Result<(), DbError> {
        sqlx::query!(
            "UPDATE conversations SET last_message_at = now() WHERE id = $1",
            id.0
        )
        .execute(tx.conn())
        .await?;
        Ok(())
    }

    async fn delete(&self, tx: &mut Tx, id: ConversationId) -> Result<(), DbError> {
        sqlx::query!("DELETE FROM conversations WHERE id = $1", id.0)
            .execute(tx.conn())
            .await?;
        Ok(())
    }

    async fn delete_by_project(
        &self,
        tx: &mut Tx,
        project_id: ProjectId,
    ) -> Result<Vec<ConversationId>, DbError> {
        let ids = sqlx::query_scalar!(
            "DELETE FROM conversations c
             USING project_conversations pc
             WHERE pc.conversation_id = c.id AND pc.project_id = $1
             RETURNING c.id",
            project_id.0
        )
        .fetch_all(tx.conn())
        .await?;
        Ok(ids.into_iter().map(ConversationId).collect())
    }

    async fn archive_by_project(&self, tx: &mut Tx, project_id: ProjectId) -> Result<(), DbError> {
        sqlx::query!(
            "UPDATE conversations c SET archived_at = now()
             FROM project_conversations pc
             WHERE pc.conversation_id = c.id AND pc.project_id = $1 AND c.archived_at IS NULL",
            project_id.0
        )
        .execute(tx.conn())
        .await?;
        Ok(())
    }

    async fn unlink_project(&self, tx: &mut Tx, project_id: ProjectId) -> Result<(), DbError> {
        sqlx::query!(
            "DELETE FROM project_conversations WHERE project_id = $1",
            project_id.0
        )
        .execute(tx.conn())
        .await?;
        Ok(())
    }

    async fn find_project_brief(
        &self,
        tx: &mut Tx,
        project: ProjectId,
    ) -> Result<Option<ProjectBrief>, DbError> {
        let row = sqlx::query!("SELECT name, instructions FROM projects WHERE id = $1", project.0)
            .fetch_optional(tx.conn())
            .await?;
        Ok(row.map(|row| ProjectBrief {
            name: row.name,
            instructions: row.instructions,
        }))
    }

    async fn find_project(&self, tx: &mut Tx, id: ConversationId) -> Result<Option<ProjectId>, DbError> {
        let project = sqlx::query_scalar!(
            "SELECT project_id FROM project_conversations WHERE conversation_id = $1",
            id.0
        )
        .fetch_optional(tx.conn())
        .await?;
        Ok(project.map(ProjectId))
    }

    async fn set_project(
        &self,
        tx: &mut Tx,
        id: ConversationId,
        project: Option<ProjectId>,
    ) -> Result<(), DbError> {
        sqlx::query!(
            "DELETE FROM project_conversations WHERE conversation_id = $1",
            id.0
        )
        .execute(tx.conn())
        .await?;
        if let Some(project) = project {
            sqlx::query!(
                "INSERT INTO project_conversations (conversation_id, project_id) VALUES ($1, $2)",
                id.0,
                project.0
            )
            .execute(tx.conn())
            .await?;
        }
        Ok(())
    }

    async fn find_project_access(
        &self,
        tx: &mut Tx,
        project: ProjectId,
        user: UserId,
    ) -> Result<ProjectAccess, DbError> {
        let role = sqlx::query_scalar!(
            r#"SELECT role::text AS "role!" FROM project_members WHERE project_id = $1 AND user_id = $2"#,
            project.0,
            user.0
        )
        .fetch_optional(tx.conn())
        .await?;
        Ok(PgConversationRepository::to_project_access(role.as_deref()))
    }

    async fn find_access_through_project(
        &self,
        tx: &mut Tx,
        conversation: ConversationId,
        user: UserId,
    ) -> Result<ProjectAccess, DbError> {
        let role = sqlx::query_scalar!(
            r#"SELECT m.role::text AS "role!"
               FROM project_conversations pc
               JOIN project_members m ON m.project_id = pc.project_id AND m.user_id = $2
               WHERE pc.conversation_id = $1"#,
            conversation.0,
            user.0
        )
        .fetch_optional(tx.conn())
        .await?;
        Ok(PgConversationRepository::to_project_access(role.as_deref()))
    }

    async fn insert_participant(
        &self,
        tx: &mut Tx,
        conversation: ConversationId,
        user: UserId,
    ) -> Result<(), DbError> {
        sqlx::query!(
            "INSERT INTO conversation_participants (conversation_id, user_id) VALUES ($1, $2)
             ON CONFLICT DO NOTHING",
            conversation.0,
            user.0,
        )
        .execute(tx.conn())
        .await?;
        Ok(())
    }

    async fn find_view(&self, tx: &mut Tx, id: ConversationId) -> Result<Option<ConversationView>, DbError> {
        let row = sqlx::query_as!(
            ViewRow,
            r#"SELECT c.id, c.title, c.created_at, c.updated_at, c.last_message_at,
                      pc.project_id AS "project_id?",
                      (SELECT r.status FROM harness_runs r
                       WHERE r.conversation_id = c.id AND r.status IN ('running', 'waiting_for_answer')
                       ORDER BY r.status = 'waiting_for_answer' DESC
                       LIMIT 1) AS "harness: StatusRow"
               FROM conversations c
               LEFT JOIN project_conversations pc ON pc.conversation_id = c.id
               WHERE c.id = $1"#,
            id.0
        )
        .fetch_optional(tx.conn())
        .await?;
        Ok(row.map(ConversationView::from))
    }

    async fn list_visible_to(
        &self,
        tx: &mut Tx,
        viewer: UserId,
        filter: ProjectFilter,
        after: Option<PageCursor>,
        limit: u32,
    ) -> Result<Vec<ConversationView>, DbError> {
        let rows = sqlx::query_as!(
            ViewRow,
            r#"SELECT c.id, c.title, c.created_at, c.updated_at, c.last_message_at,
                      pc.project_id AS "project_id?",
                      (SELECT r.status FROM harness_runs r
                       WHERE r.conversation_id = c.id AND r.status IN ('running', 'waiting_for_answer')
                       ORDER BY r.status = 'waiting_for_answer' DESC
                       LIMIT 1) AS "harness: StatusRow"
               FROM conversations c
               LEFT JOIN project_conversations pc ON pc.conversation_id = c.id
               WHERE (
                   EXISTS (
                       SELECT 1 FROM conversation_participants p
                       WHERE p.conversation_id = c.id AND p.user_id = $1
                   )
                   -- Project members see the project's chats in the project, not in
                   -- their own list until they join by posting.
                   OR ($5::uuid IS NOT NULL AND EXISTS (
                       SELECT 1 FROM project_members m
                       WHERE m.project_id = $5 AND m.user_id = $1
                   ))
               )
                 AND ($2::timestamptz IS NULL OR (c.last_message_at, c.id) < ($2, $3::uuid))
                 AND ($5::uuid IS NULL OR pc.project_id = $5)
                 AND (NOT $6::boolean OR pc.project_id IS NULL)
               ORDER BY c.last_message_at DESC, c.id DESC
               LIMIT $4"#,
            viewer.0,
            after.map(|c| c.at),
            after.map(|c| c.id),
            i64::from(limit),
            match filter {
                ProjectFilter::Only(project) => Some(project.0),
                ProjectFilter::Any | ProjectFilter::Unassigned => None,
            },
            filter == ProjectFilter::Unassigned,
        )
        .fetch_all(tx.conn())
        .await?;
        Ok(rows.into_iter().map(ConversationView::from).collect())
    }
}

impl PgConversationRepository {
    fn to_project_access(role: Option<&str>) -> ProjectAccess {
        match role {
            Some("admin" | "member") => ProjectAccess::Edit,
            Some(_) => ProjectAccess::Read,
            None => ProjectAccess::None,
        }
    }

    async fn load_participants(
        tx: &mut Tx,
        row: Option<ConversationRow>,
    ) -> Result<Option<Conversation>, DbError> {
        let Some(row) = row else {
            return Ok(None);
        };
        let participants = sqlx::query_scalar!(
            "SELECT user_id FROM conversation_participants WHERE conversation_id = $1",
            row.id
        )
        .fetch_all(tx.conn())
        .await?;
        Ok(Some(Conversation::restore(
            ConversationId(row.id),
            UserId(row.created_by_user_id),
            row.title.as_deref().and_then(|t| Title::parse(t).ok()),
            participants.into_iter().map(UserId).collect::<BTreeSet<_>>(),
        )))
    }
}
