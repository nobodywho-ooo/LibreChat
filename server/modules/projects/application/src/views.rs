use chrono::{DateTime, Utc};
use projects_domain::ProjectRole;
use shared_application::PageCursor;
use shared_domain::{ProjectId, UserId};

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
    pub fn to_cursor(&self) -> PageCursor {
        PageCursor {
            at: self.last_activity_at,
            id: self.id.0,
        }
    }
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberCandidateView {
    pub user_id: UserId,
    pub name: String,
    pub email: String,
}
