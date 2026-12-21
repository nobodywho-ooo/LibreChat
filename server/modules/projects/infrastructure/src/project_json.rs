use chrono::{DateTime, Utc};
use projects_application::{MemberCandidateView, ProjectDetail, ProjectMemberView, ProjectSummaryView};
use projects_domain::ProjectRole;
use serde::{Deserialize, Serialize};
use shared_application::Page;
use shared_infrastructure::PageToken;

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum RoleJson {
    Admin,
    Member,
    Guest,
}

impl From<ProjectRole> for RoleJson {
    fn from(role: ProjectRole) -> Self {
        match role {
            ProjectRole::Admin => Self::Admin,
            ProjectRole::Member => Self::Member,
            ProjectRole::Guest => Self::Guest,
        }
    }
}

impl From<RoleJson> for ProjectRole {
    fn from(role: RoleJson) -> Self {
        match role {
            RoleJson::Admin => Self::Admin,
            RoleJson::Member => Self::Member,
            RoleJson::Guest => Self::Guest,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ProjectSummaryJson {
    id: String,
    name: String,
    description: String,
    role: RoleJson,
    conversation_count: i64,
    last_activity_at: DateTime<Utc>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    version: i64,
}

impl From<ProjectSummaryView> for ProjectSummaryJson {
    fn from(view: ProjectSummaryView) -> Self {
        Self {
            id: view.id.to_string(),
            name: view.name,
            description: view.description,
            role: view.role.into(),
            conversation_count: view.conversation_count,
            last_activity_at: view.last_activity_at,
            created_at: view.created_at,
            updated_at: view.updated_at,
            version: view.version,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ProjectPageJson {
    projects: Vec<ProjectSummaryJson>,
    next_cursor: Option<String>,
}

impl ProjectPageJson {
    pub(crate) fn new(page: Page<ProjectSummaryView>) -> Self {
        Self {
            projects: page.items.into_iter().map(ProjectSummaryJson::from).collect(),
            next_cursor: page.next.map(PageToken::encode),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ProjectJson {
    id: String,
    name: String,
    description: String,
    instructions: String,
    role: RoleJson,
    conversation_count: i64,
    last_activity_at: DateTime<Utc>,
    version: i64,
    archived_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MemberJson {
    user_id: String,
    role: RoleJson,
    name: String,
    email: String,
}

impl From<ProjectMemberView> for MemberJson {
    fn from(member: ProjectMemberView) -> Self {
        Self {
            user_id: member.user_id.to_string(),
            role: member.role.into(),
            name: member.name,
            email: member.email,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MemberCandidateJson {
    user_id: String,
    name: String,
    email: String,
}

impl From<MemberCandidateView> for MemberCandidateJson {
    fn from(candidate: MemberCandidateView) -> Self {
        Self {
            user_id: candidate.user_id.to_string(),
            name: candidate.name,
            email: candidate.email,
        }
    }
}

#[derive(Serialize)]
pub(crate) struct ProjectDetailJson {
    project: ProjectJson,
    members: Vec<MemberJson>,
}

impl From<ProjectDetail> for ProjectDetailJson {
    fn from(detail: ProjectDetail) -> Self {
        let view = detail.project;
        Self {
            project: ProjectJson {
                id: view.id.to_string(),
                name: view.name,
                description: view.description,
                instructions: view.instructions,
                role: detail.role.into(),
                conversation_count: view.conversation_count,
                last_activity_at: view.last_activity_at,
                version: view.version,
                archived_at: view.archived_at,
                created_at: view.created_at,
                updated_at: view.updated_at,
            },
            members: view.members.into_iter().map(MemberJson::from).collect(),
        }
    }
}
