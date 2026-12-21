use chrono::{DateTime, Utc};
use shared_domain::{Role, UserId};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UserSort {
    #[default]
    CreatedAt,
    Name,
    Email,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortDirection {
    Asc,
    #[default]
    Desc,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserListQuery {
    pub search: Option<String>,
    pub role: Option<Role>,
    pub sort: UserSort,
    pub direction: SortDirection,
    pub limit: u32,
    pub offset: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserListItemView {
    pub id: UserId,
    pub role: Role,
    pub email: String,
    pub name: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserListView {
    pub users: Vec<UserListItemView>,
    pub total: i64,
}
