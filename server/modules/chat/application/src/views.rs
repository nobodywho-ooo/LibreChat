use chat_domain::{ConversationId, Message, ProjectId, ProjectRole};
use chrono::{DateTime, Utc};
use shared_domain::UserId;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConversationView {
    pub id: ConversationId,
    pub title: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub last_message_at: DateTime<Utc>,
}

impl ConversationView {
    pub fn to_cursor(&self) -> ConversationCursor {
        ConversationCursor {
            last_message_at: self.last_message_at,
            id: self.id,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConversationCursor {
    pub last_message_at: DateTime<Utc>,
    pub id: ConversationId,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageView {
    pub message: Message,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectSummaryView {
    pub id: ProjectId,
    pub name: String,
    pub description: String,
    pub role: ProjectRole,
    pub conversation_count: i64,
    pub last_activity_at: DateTime<Utc>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub version: i64,
}

impl ProjectSummaryView {
    pub fn to_cursor(&self) -> ProjectCursor {
        ProjectCursor {
            last_activity_at: self.last_activity_at,
            id: self.id,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProjectCursor {
    pub last_activity_at: DateTime<Utc>,
    pub id: ProjectId,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectView {
    pub id: ProjectId,
    pub name: String,
    pub description: String,
    pub instructions: String,
    pub members: Vec<ProjectMemberView>,
    pub conversation_count: i64,
    pub last_activity_at: DateTime<Utc>,
    pub archived_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub version: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectMemberView {
    pub user_id: UserId,
    pub role: ProjectRole,
    pub name: String,
    pub email: String,
}
