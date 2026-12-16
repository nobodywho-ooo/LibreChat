use chat_domain::{ConversationId, Message};
use chrono::{DateTime, Utc};
use shared_application::PageCursor;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConversationView {
    pub id: ConversationId,
    pub title: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub last_message_at: DateTime<Utc>,
}

impl ConversationView {
    pub fn to_cursor(&self) -> PageCursor {
        PageCursor {
            at: self.last_message_at,
            id: self.id.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageView {
    pub message: Message,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}
