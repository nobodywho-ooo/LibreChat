use chat_application::{MessageRepository, MessageView};
use chat_domain::{Author, ContentPart, ConversationId, Message, MessageId, MessageStatus, Thread};
use chrono::{DateTime, Utc};
use shared_application::{DbError, Tx};
use shared_domain::UserId;
use sqlx::types::Json;
use uuid::Uuid;

use super::ContentPartJson;

#[derive(Clone, Copy, Default)]
pub struct PgMessageRepository;

#[derive(Debug, Clone, Copy, sqlx::Type)]
#[sqlx(type_name = "message_status", rename_all = "snake_case")]
enum StatusRow {
    Complete,
    Unfinished,
    Error,
}

impl From<MessageStatus> for StatusRow {
    fn from(status: MessageStatus) -> Self {
        match status {
            MessageStatus::Complete => Self::Complete,
            MessageStatus::Unfinished => Self::Unfinished,
            MessageStatus::Error => Self::Error,
        }
    }
}

impl From<StatusRow> for MessageStatus {
    fn from(status: StatusRow) -> Self {
        match status {
            StatusRow::Complete => Self::Complete,
            StatusRow::Unfinished => Self::Unfinished,
            StatusRow::Error => Self::Error,
        }
    }
}

struct MessageRow {
    id: Uuid,
    conversation_id: Uuid,
    parent_id: Option<Uuid>,
    author_user_id: Option<Uuid>,
    content: Json<Vec<ContentPartJson>>,
    status: StatusRow,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl TryFrom<MessageRow> for MessageView {
    type Error = DbError;

    fn try_from(row: MessageRow) -> Result<Self, Self::Error> {
        let author = row
            .author_user_id
            .map_or(Author::Model, |user| Author::User(UserId(user)));
        Ok(Self {
            message: Message::restore(
                MessageId(row.id),
                ConversationId(row.conversation_id),
                row.parent_id.map(MessageId),
                author,
                row.content.0.into_iter().map(ContentPart::from).collect(),
                row.status.into(),
            ),
            created_at: row.created_at,
            updated_at: row.updated_at,
        })
    }
}

impl MessageRepository for PgMessageRepository {
    async fn find(&self, tx: &mut Tx, id: MessageId) -> Result<Option<Message>, DbError> {
        let row = sqlx::query_as!(
            MessageRow,
            r#"SELECT id, conversation_id, parent_id, author_user_id,
                      content AS "content: Json<Vec<ContentPartJson>>",
                      status AS "status: StatusRow",
                      created_at, updated_at
               FROM messages WHERE id = $1"#,
            id.0
        )
        .fetch_optional(tx.conn())
        .await?;
        row.map(|row| MessageView::try_from(row).map(|view| view.message))
            .transpose()
    }

    async fn insert_if_absent(&self, tx: &mut Tx, message: &Message) -> Result<bool, DbError> {
        let author_user_id = match message.author() {
            Author::User(user) => Some(user.0),
            Author::Model => None,
        };
        let content: Vec<ContentPartJson> = message.content().iter().map(Into::into).collect();
        let result = sqlx::query!(
            "INSERT INTO messages
                 (id, conversation_id, parent_id, author_user_id, content, status)
             VALUES ($1, $2, $3, $4, $5, $6)
             ON CONFLICT (id) DO NOTHING",
            message.id().0,
            message.conversation_id().0,
            message.parent_id().map(|p| p.0),
            author_user_id,
            Json(content) as _,
            StatusRow::from(message.status()) as StatusRow,
        )
        .execute(tx.conn())
        .await?;
        Ok(result.rows_affected() == 1)
    }

    async fn load_thread(&self, tx: &mut Tx, id: ConversationId) -> Result<Thread, DbError> {
        let views = self.list_by_conversation(tx, id).await?;
        Ok(Thread::restore(
            views.into_iter().map(|view| view.message).collect(),
        ))
    }

    async fn list_by_conversation(
        &self,
        tx: &mut Tx,
        id: ConversationId,
    ) -> Result<Vec<MessageView>, DbError> {
        let rows = sqlx::query_as!(
            MessageRow,
            r#"SELECT id, conversation_id, parent_id, author_user_id,
                      content AS "content: Json<Vec<ContentPartJson>>",
                      status AS "status: StatusRow",
                      created_at, updated_at
               FROM messages WHERE conversation_id = $1
               ORDER BY created_at, id"#,
            id.0
        )
        .fetch_all(tx.conn())
        .await?;
        rows.into_iter().map(MessageView::try_from).collect()
    }
}
