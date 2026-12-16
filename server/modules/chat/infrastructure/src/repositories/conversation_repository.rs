use std::collections::BTreeSet;

use chat_application::{ConversationRepository, ConversationView};
use chat_domain::{Conversation, ConversationId, Title};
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
}

impl From<ViewRow> for ConversationView {
    fn from(row: ViewRow) -> Self {
        Self {
            id: ConversationId(row.id),
            title: row.title,
            created_at: row.created_at,
            updated_at: row.updated_at,
            last_message_at: row.last_message_at,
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

    async fn is_project_editor(
        &self,
        tx: &mut Tx,
        project: ProjectId,
        user: UserId,
    ) -> Result<bool, DbError> {
        let is_editor = sqlx::query_scalar!(
            r#"SELECT EXISTS (
                   SELECT 1 FROM project_members
                   WHERE project_id = $1 AND user_id = $2 AND role IN ('admin', 'member')
               ) AS "is_editor!""#,
            project.0,
            user.0
        )
        .fetch_one(tx.conn())
        .await?;
        Ok(is_editor)
    }

    async fn find_view(&self, tx: &mut Tx, id: ConversationId) -> Result<Option<ConversationView>, DbError> {
        let row = sqlx::query_as!(
            ViewRow,
            "SELECT id, title, created_at, updated_at, last_message_at
             FROM conversations WHERE id = $1",
            id.0
        )
        .fetch_optional(tx.conn())
        .await?;
        Ok(row.map(ConversationView::from))
    }

    async fn list_by_participant(
        &self,
        tx: &mut Tx,
        participant: UserId,
        after: Option<PageCursor>,
        limit: u32,
    ) -> Result<Vec<ConversationView>, DbError> {
        let rows = sqlx::query_as!(
            ViewRow,
            "SELECT c.id, c.title, c.created_at, c.updated_at, c.last_message_at
             FROM conversations c
             JOIN conversation_participants p ON p.conversation_id = c.id AND p.user_id = $1
             WHERE $2::timestamptz IS NULL OR (c.last_message_at, c.id) < ($2, $3::uuid)
             ORDER BY c.last_message_at DESC, c.id DESC
             LIMIT $4",
            participant.0,
            after.map(|c| c.at),
            after.map(|c| c.id),
            i64::from(limit),
        )
        .fetch_all(tx.conn())
        .await?;
        Ok(rows.into_iter().map(ConversationView::from).collect())
    }
}

impl PgConversationRepository {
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
