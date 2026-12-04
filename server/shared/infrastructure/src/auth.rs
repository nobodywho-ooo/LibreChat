use std::future::Future;

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use shared_application::Committed;
use shared_domain::Actor;

use crate::ApiError;
use crate::kratos::{Identity, KratosClient, SessionCredential, Traits};

/// Implemented by the app state. This crate resolves the Kratos session;
/// mapping the identity to our user and role belongs to user-management,
/// which the app wires in here.
pub trait Authenticator: Clone + Send + Sync + 'static {
    fn kratos(&self) -> &KratosClient;

    fn resolve_actor(
        &self,
        identity: &Identity,
    ) -> impl Future<Output = Result<Committed<Actor>, ApiError>> + Send;
}

/// The signed-in user making the request, with the identity traits (email,
/// name) from their Kratos session. Rejects with 401 when there is no valid session.
#[derive(Debug, Clone)]
pub struct CurrentActor {
    pub actor: Actor,
    pub traits: Traits,
}

impl<S: Authenticator> FromRequestParts<S> for CurrentActor {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let credential = SessionCredential::from_headers(&parts.headers).ok_or(ApiError::Unauthorized)?;
        let session = state
            .kratos()
            .fetch_session(&credential)
            .await
            .map_err(|err| {
                tracing::warn!(error = %err, "kratos whoami failed");
                ApiError::BadGateway
            })?
            .ok_or(ApiError::Unauthorized)?;
        let actor = state.resolve_actor(&session.identity).await?.into_inner();
        Ok(Self {
            actor,
            traits: session.identity.traits,
        })
    }
}
