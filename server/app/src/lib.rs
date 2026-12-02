//! Composition root: merges module routers into the API and wires shared
//! middleware. Binaries in `src/bin` only load config and call into here.

use axum::Router;
use axum::extract::{FromRef, State};
use axum::http::{HeaderName, Request};
use axum::routing::get;
use platform::{ApiError, Committed, Db, ReadAccess};
use tower_http::request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer};
use tower_http::trace::TraceLayer;

pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("../migrations");

const REQUEST_ID: HeaderName = HeaderName::from_static("x-request-id");

#[derive(Clone)]
pub struct AppState {
    pub db: Db,
}

impl FromRef<AppState> for Db {
    fn from_ref(state: &AppState) -> Self {
        state.db.clone()
    }
}

pub fn router(state: AppState) -> Router {
    // Module routers merge here as they are ported. Anything else under /api is
    // not ported yet and answers 501 so the frontend shows what is missing.
    let api = Router::new().fallback(not_implemented);

    Router::new()
        .route("/health", get(health))
        .route("/health/ready", get(ready))
        .nest("/api", api)
        .with_state(state)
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

async fn health() -> &'static str {
    "ok"
}

async fn ready(State(db): State<Db>) -> Result<Committed<&'static str>, ApiError> {
    let mut tx = db.read().await?;
    sqlx::query("SELECT 1").execute(tx.conn()).await?;
    Ok(tx.commit("ok").await?)
}

async fn not_implemented() -> ApiError {
    ApiError::NotImplemented
}

/// Resolves on Ctrl-C or SIGTERM so in-flight requests can finish.
pub async fn shutdown_signal() {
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
