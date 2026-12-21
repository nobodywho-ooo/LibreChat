//! Composition root: merges module routers into the API and wires shared
//! middleware. Binaries in `src/bin` only load config and call into here.

use axum::Router;
use axum::extract::{FromRef, State};
use axum::http::{HeaderName, Request};
use axum::routing::get;
use shared_application::{Committed, Db};
use shared_domain::Actor;
use shared_infrastructure::kratos::Identity;
use shared_infrastructure::{ApiError, Authenticator, KratosClient, KratosProxy};
use tower_http::request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer};
use tower_http::trace::TraceLayer;

pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!();

const REQUEST_ID: HeaderName = HeaderName::from_static("x-request-id");

#[derive(Clone)]
pub struct AppState {
    pub db: Db,
    pub kratos: KratosClient,
    pub user_management: user_management_infrastructure::Service,
    pub chat: chat_infrastructure::Chat,
    pub projects: projects_infrastructure::Projects,
    pub files: files_infrastructure::Files,
    pub audit: audit_infrastructure::Audit,
}

impl FromRef<AppState> for Db {
    fn from_ref(state: &AppState) -> Self {
        state.db.clone()
    }
}

impl FromRef<AppState> for KratosClient {
    fn from_ref(state: &AppState) -> Self {
        state.kratos.clone()
    }
}

impl FromRef<AppState> for user_management_infrastructure::Service {
    fn from_ref(state: &AppState) -> Self {
        state.user_management.clone()
    }
}

impl FromRef<AppState> for chat_infrastructure::Chat {
    fn from_ref(state: &AppState) -> Self {
        state.chat.clone()
    }
}

impl FromRef<AppState> for projects_infrastructure::Projects {
    fn from_ref(state: &AppState) -> Self {
        state.projects.clone()
    }
}

impl FromRef<AppState> for files_infrastructure::Files {
    fn from_ref(state: &AppState) -> Self {
        state.files.clone()
    }
}

impl FromRef<AppState> for audit_infrastructure::Audit {
    fn from_ref(state: &AppState) -> Self {
        state.audit.clone()
    }
}

impl Authenticator for AppState {
    fn kratos(&self) -> &KratosClient {
        &self.kratos
    }

    async fn resolve_actor(&self, identity: &Identity) -> Result<Committed<Actor>, ApiError> {
        user_management_infrastructure::SessionResolver::resolve_actor(
            &self.db,
            &self.user_management,
            identity,
        )
        .await
    }
}

impl AppState {
    pub fn build_router(self) -> Router {
        // Module routers merge here as they are ported. Anything else under /api is
        // not ported yet and answers 501 so the frontend shows what is missing.
        let api = Router::new()
            .merge(user_management_infrastructure::UserEndpoints::build_router())
            .merge(chat_infrastructure::ChatEndpoints::build_router())
            .merge(projects_infrastructure::ProjectEndpoints::build_router())
            .merge(files_infrastructure::FileEndpoints::build_router())
            .merge(audit_infrastructure::AuditEndpoints::build_router())
            .nest("/identity", KratosProxy::build_router())
            .fallback(Self::respond_not_implemented);

        Router::new()
            .route("/health", get(Self::check_health))
            .route("/health/ready", get(Self::check_readiness))
            .nest("/api", api)
            .with_state(self)
            .layer(PropagateRequestIdLayer::new(REQUEST_ID))
            .layer(TraceLayer::new_for_http().make_span_with(|req: &Request<_>| {
                let request_id = req
                    .headers()
                    .get(&REQUEST_ID)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("");
                tracing::info_span!("http", method = %req.method(), uri = %req.uri(), request_id)
            }))
            .layer(SetRequestIdLayer::new(REQUEST_ID, MakeRequestUuid))
    }

    async fn check_health() -> &'static str {
        "ok"
    }

    async fn check_readiness(State(db): State<Db>) -> Result<Committed<&'static str>, ApiError> {
        let mut tx = db.read(Actor::System).await?;
        sqlx::query("SELECT 1")
            .execute(tx.conn())
            .await
            .map_err(|err| ApiError::Internal(err.into()))?;
        Ok(tx.commit("ok").await?)
    }

    async fn respond_not_implemented() -> ApiError {
        ApiError::NotImplemented
    }
}

pub struct Shutdown;

impl Shutdown {
    pub async fn wait() {
        let ctrl_c = async {
            let _ = tokio::signal::ctrl_c().await;
        };
        #[cfg(unix)]
        let terminate = async {
            if let Ok(mut sig) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
                sig.recv().await;
            }
        };
        #[cfg(not(unix))]
        let terminate = std::future::pending::<()>();

        tokio::select! {
            () = ctrl_c => {},
            () = terminate => {},
        }
    }
}
