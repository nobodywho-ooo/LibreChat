#![allow(clippy::unwrap_used)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::{FromRef, State};
use axum::http::{HeaderMap, Request, StatusCode};
use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use shared_application::{Committed, Db};
use shared_domain::Actor;
use shared_infrastructure::kratos::Identity;
use shared_infrastructure::{ApiError, Authenticator, KratosClient};
use tower::ServiceExt;
use user_management_infrastructure::Service;
use uuid::Uuid;

/// Session token → (identity id, email, name), served by a stand-in for Kratos' whoami.
type Sessions = Arc<Mutex<HashMap<String, (Uuid, String, String)>>>;

async fn serve_whoami(State(sessions): State<Sessions>, headers: HeaderMap) -> impl IntoResponse {
    let token = headers
        .get("x-session-token")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    let session = sessions.lock().unwrap().get(token).cloned();
    match session {
        Some((id, email, name)) => {
            Json(json!({ "identity": { "id": id, "traits": { "email": email, "name": name } } }))
                .into_response()
        }
        None => StatusCode::UNAUTHORIZED.into_response(),
    }
}

async fn start_fake_kratos(sessions: Sessions) -> KratosClient {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let app = Router::new()
        .route("/sessions/whoami", get(serve_whoami))
        .with_state(sessions);
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    KratosClient::new(&url).unwrap()
}

#[derive(Clone)]
struct TestState {
    db: Db,
    kratos: KratosClient,
    user_management: Service,
}

impl FromRef<TestState> for Db {
    fn from_ref(state: &TestState) -> Self {
        state.db.clone()
    }
}

impl FromRef<TestState> for Service {
    fn from_ref(state: &TestState) -> Self {
        state.user_management.clone()
    }
}

impl Authenticator for TestState {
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

async fn get_user(app: &Router, token: Option<&str>) -> (StatusCode, Value) {
    let mut req = Request::get("/api/user");
    if let Some(token) = token {
        req = req.header("authorization", format!("Bearer {token}"));
    }
    let res = app
        .clone()
        .oneshot(req.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = res.status();
    let body = res.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

#[sqlx::test(migrations = "../../../migrations")]
async fn current_user_is_provisioned_on_first_request(pool: sqlx::PgPool) {
    let sessions = Sessions::default();
    let identity = Uuid::now_v7();
    sessions.lock().unwrap().insert(
        "alice".into(),
        (identity, "alice@example.com".into(), "Alice".into()),
    );

    let state = TestState {
        db: Db::from_pool(pool),
        kratos: start_fake_kratos(sessions.clone()).await,
        user_management: user_management_infrastructure::Service::default(),
    };
    let app = Router::new()
        .nest(
            "/api",
            user_management_infrastructure::UserEndpoints::build_router(),
        )
        .with_state(state);

    let (status, first) = get_user(&app, Some("alice")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(first["email"], "alice@example.com");
    assert_eq!(first["name"], "Alice");
    assert_eq!(first["role"], "USER");

    let (_, again) = get_user(&app, Some("alice")).await;
    assert_eq!(again["id"], first["id"], "same identity, same user");

    sessions.lock().unwrap().insert(
        "alice".into(),
        (identity, "alicia@example.com".into(), "Alicia".into()),
    );
    let (_, renamed) = get_user(&app, Some("alice")).await;
    assert_eq!(renamed["id"], first["id"]);
    assert_eq!(renamed["email"], "alicia@example.com");
    assert_eq!(renamed["name"], "Alicia");
}

#[sqlx::test(migrations = "../../../migrations")]
async fn invalid_or_missing_session_is_401(pool: sqlx::PgPool) {
    let state = TestState {
        db: Db::from_pool(pool),
        kratos: start_fake_kratos(Sessions::default()).await,
        user_management: user_management_infrastructure::Service::default(),
    };
    let app = Router::new()
        .nest(
            "/api",
            user_management_infrastructure::UserEndpoints::build_router(),
        )
        .with_state(state);

    assert_eq!(get_user(&app, None).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(get_user(&app, Some("nope")).await.0, StatusCode::UNAUTHORIZED);
}
