use axum::extract::{FromRef, State};
use axum::routing::get;
use axum::{Json, Router};
use serde::Serialize;
use shared_application::{Committed, Db};
use shared_infrastructure::kratos::Traits;
use shared_infrastructure::{ApiError, Authenticator, CurrentActor};
use user_management_application::GetCurrentUserError;
use user_management_domain::User;

use crate::Service;

pub fn router<S>() -> Router<S>
where
    S: Authenticator,
    Db: FromRef<S>,
    Service: FromRef<S>,
{
    Router::new().route("/user", get(current_user))
}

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
    fn new(user: User, traits: Traits) -> Self {
        Self {
            id: user.id.to_string(),
            username: traits.email.clone(),
            email: traits.email,
            name: traits.name,
            avatar: String::new(),
            role: user.role.as_str(),
            provider: "local",
        }
    }
}

async fn current_user(
    State(db): State<Db>,
    State(user_management): State<Service>,
    CurrentActor { actor, traits }: CurrentActor,
) -> Result<Committed<Json<UserResponse>>, ApiError> {
    let mut tx = db.read(actor).await?;
    let user = user_management
        .get_current_user(&mut tx)
        .await
        .map_err(|err| match err {
            GetCurrentUserError::NotFound => ApiError::NotFound,
            GetCurrentUserError::Database(err) => err.into(),
        })?;
    Ok(tx.commit(Json(UserResponse::new(user, traits))).await?)
}
