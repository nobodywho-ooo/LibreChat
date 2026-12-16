use chat_domain::{ConversationId, Message};
use chrono::{DateTime, Utc};
use shared_application::PageCursor;
use shared_domain::ProjectId;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConversationView {
    pub id: ConversationId,
    pub title: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub last_message_at: DateTime<Utc>,
    pub project: Option<ProjectId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectFilter {
    Any,
    Only(ProjectId),
    Unassigned,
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
