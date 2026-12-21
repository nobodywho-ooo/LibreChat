use axum::extract::{FromRef, Query, State};
use axum::routing::get;
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use shared_application::{Committed, Db};
use shared_domain::Role;
use shared_infrastructure::{ApiError, Authenticator, CurrentActor};
use user_management_application::{
    GetCurrentUserError, ListUsersError, SortDirection, UserListItemView, UserListQuery, UserSort,
};
use user_management_domain::User;

use crate::Service;

/// `TUser` from `packages/data-provider`. Fields LibreChat has but we do not
/// model yet get neutral values so the client keeps working.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct UserResponse {
    id: String,
    username: String,
    email: String,
    name: String,
    avatar: String,
    role: &'static str,
    provider: &'static str,
}

impl UserResponse {
    fn new(user: User) -> Self {
        Self {
            id: user.id.to_string(),
            username: user.profile.email.clone(),
            email: user.profile.email,
            name: user.profile.name,
            avatar: String::new(),
            role: user.role.as_str(),
            provider: "local",
        }
    }
}

const DEFAULT_USER_PAGE_SIZE: u32 = 50;
const MAX_USER_PAGE_SIZE: u32 = 200;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ListUsersQuery {
    search: Option<String>,
    role: Option<String>,
    provider: Option<String>,
    sort_by: Option<SortByJson>,
    sort_direction: Option<SortDirectionJson>,
    limit: Option<u32>,
    offset: Option<u32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum SortByJson {
    CreatedAt,
    Name,
    Email,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum SortDirectionJson {
    Asc,
    Desc,
}

#[derive(Serialize)]
struct UserPageResponse {
    users: Vec<AdminUserResponse>,
    total: i64,
    limit: u32,
    offset: u32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AdminUserResponse {
    id: String,
    name: String,
    username: String,
    email: String,
    avatar: String,
    role: &'static str,
    provider: &'static str,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl From<UserListItemView> for AdminUserResponse {
    fn from(user: UserListItemView) -> Self {
        Self {
            id: user.id.to_string(),
            name: user.name,
            username: user.email.clone(),
            email: user.email,
            avatar: String::new(),
            role: user.role.as_str(),
            provider: "local",
            created_at: user.created_at,
            updated_at: user.updated_at,
        }
    }
}

pub struct UserEndpoints;

impl UserEndpoints {
    pub fn build_router<S>() -> Router<S>
    where
        S: Authenticator,
        Db: FromRef<S>,
        Service: FromRef<S>,
    {
        Router::new()
            .route("/user", get(Self::show_current_user))
            .route("/admin/users", get(Self::list_users))
    }

    async fn list_users(
        State(db): State<Db>,
        State(user_management): State<Service>,
        CurrentActor { actor, .. }: CurrentActor,
        Query(params): Query<ListUsersQuery>,
    ) -> Result<Committed<Json<UserPageResponse>>, ApiError> {
        let role = match params.role.as_deref().filter(|role| !role.is_empty()) {
            None => None,
            Some(role) => Some(
                role.to_uppercase()
                    .parse::<Role>()
                    .map_err(|_| ApiError::BadRequest { code: "invalid_role" })?,
            ),
        };
        let query = UserListQuery {
            search: params.search,
            role,
            sort: match params.sort_by {
                None | Some(SortByJson::CreatedAt) => UserSort::CreatedAt,
                Some(SortByJson::Name) => UserSort::Name,
                Some(SortByJson::Email) => UserSort::Email,
            },
            direction: match params.sort_direction {
                Some(SortDirectionJson::Asc) => SortDirection::Asc,
                None | Some(SortDirectionJson::Desc) => SortDirection::Desc,
            },
            limit: params
                .limit
                .unwrap_or(DEFAULT_USER_PAGE_SIZE)
                .clamp(1, MAX_USER_PAGE_SIZE),
            offset: params.offset.unwrap_or(0),
        };
        let mut tx = db.read(actor).await?;
        let mut page = user_management
            .list_users(&mut tx, &query)
            .await
            .map_err(|err| match err {
                ListUsersError::Forbidden => ApiError::Forbidden,
                ListUsersError::Database(err) => err.into(),
            })?;
        // Every account signs in with a Kratos password, which the client calls "local".
        if params
            .provider
            .as_deref()
            .is_some_and(|p| !p.is_empty() && p != "local")
        {
            page.users.clear();
            page.total = 0;
        }
        let response = UserPageResponse {
            users: page.users.into_iter().map(AdminUserResponse::from).collect(),
            total: page.total,
            limit: query.limit,
            offset: query.offset,
        };
        Ok(tx.commit(Json(response)).await?)
    }

    async fn show_current_user(
        State(db): State<Db>,
        State(user_management): State<Service>,
        CurrentActor { actor, .. }: CurrentActor,
    ) -> Result<Committed<Json<UserResponse>>, ApiError> {
        let mut tx = db.read(actor).await?;
        let user = user_management
            .get_current_user(&mut tx)
            .await
            .map_err(|err| match err {
                GetCurrentUserError::NotFound => ApiError::NotFound,
                GetCurrentUserError::Database(err) => err.into(),
            })?;
        Ok(tx.commit(Json(UserResponse::new(user))).await?)
    }
}
