#![allow(clippy::unwrap_used)]

mod common;

use std::collections::HashMap;
use std::sync::Arc;

use audit_infrastructure::{Audit, AuditEndpoints};
use axum::body::Body;
use axum::extract::{FromRef, State};
use axum::http::{HeaderMap, Method, Request, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use shared_application::{Committed, Db};
use shared_domain::{Actor, AuditEvent, ProjectRole};
use shared_infrastructure::kratos::Identity;
use shared_infrastructure::{ApiError, Authenticator, KratosClient};
use tower::ServiceExt;
use uuid::Uuid;

use common::{build_entry, create_named_user, create_project_with, record};

async fn serve_whoami(State(sessions): State<Arc<HashMap<String, Uuid>>>, headers: HeaderMap) -> Response {
    let token = headers
        .get("x-session-token")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    match sessions.get(token) {
        Some(id) => {
            Json(json!({ "identity": { "id": id, "traits": { "email": "x@example.com" } } })).into_response()
        }
        None => StatusCode::UNAUTHORIZED.into_response(),
    }
}

#[derive(Clone)]
struct TestState {
    db: Db,
    kratos: KratosClient,
    audit: Audit,
    actors: Arc<HashMap<Uuid, Actor>>,
}

impl FromRef<TestState> for Db {
    fn from_ref(state: &TestState) -> Self {
        state.db.clone()
    }
}

impl FromRef<TestState> for Audit {
    fn from_ref(state: &TestState) -> Self {
        state.audit.clone()
    }
}

impl Authenticator for TestState {
    fn kratos(&self) -> &KratosClient {
        &self.kratos
    }

    async fn resolve_actor(&self, identity: &Identity) -> Result<Committed<Actor>, ApiError> {
        let actor = *self.actors.get(&identity.id).ok_or(ApiError::Unauthorized)?;
        Ok(self.db.read(Actor::System).await?.commit(actor).await?)
    }
}

struct TestApp {
    router: Router,
}

impl TestApp {
    async fn start(db: Db, users: &[(&str, Actor)]) -> Self {
        let identities: Vec<(String, Uuid, Actor)> = users
            .iter()
            .map(|(token, actor)| ((*token).to_owned(), Uuid::now_v7(), *actor))
            .collect();
        let sessions: HashMap<String, Uuid> = identities.iter().map(|(t, id, _)| (t.clone(), *id)).collect();
        let actors: HashMap<Uuid, Actor> = identities.iter().map(|(_, id, a)| (*id, *a)).collect();

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let kratos_url = format!("http://{}", listener.local_addr().unwrap());
        let kratos = Router::new()
            .route("/sessions/whoami", get(serve_whoami))
            .with_state(Arc::new(sessions));
        tokio::spawn(async move { axum::serve(listener, kratos).await.unwrap() });

        let state = TestState {
            db,
            kratos: KratosClient::new(&kratos_url).unwrap(),
            audit: Audit::default(),
            actors: Arc::new(actors),
        };
        Self {
            router: Router::new()
                .nest("/api", AuditEndpoints::build_router())
                .with_state(state),
        }
    }

    async fn call(&self, method: Method, uri: &str, token: &str, body: Option<Value>) -> (StatusCode, Value) {
        let request = Request::builder()
            .method(method)
            .uri(uri)
            .header("x-session-token", token)
            .header("content-type", "application/json")
            .body(body.map_or_else(Body::empty, |b| Body::from(b.to_string())))
            .unwrap();
        let response = self.router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }
}

#[sqlx::test(migrations = "../../../migrations")]
async fn members_list_a_projects_audit_log(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_named_user(&db, "Alice").await;
    let bob = create_named_user(&db, "Bob").await;
    let mallory = create_named_user(&db, "Mallory").await;
    let launch = create_project_with(&db, "Launch", &[(alice, "admin"), (bob, "guest")]).await;
    let entry = build_entry(
        0,
        alice,
        AuditEvent::ProjectMemberRoleChanged {
            project: launch,
            member: bob.user_id().unwrap(),
            old_role: ProjectRole::Guest,
            new_role: ProjectRole::Member,
        },
    );
    record(&db, entry.clone()).await;
    let app = TestApp::start(db, &[("bob", bob), ("mallory", mallory)]).await;
    let log = format!("/api/projects/{launch}/audit-log");

    let (status, page) = app.call(Method::GET, &log, "bob", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        page,
        json!({
            "entries": [{
                "id": entry.id().0.to_string(),
                "occurredAt": "2027-01-15T08:00:00Z",
                "actor": {
                    "id": alice.user_id().unwrap().to_string(),
                    "name": "Alice",
                    "email": "alice@example.com",
                },
                "action": "project_member_role_changed",
                "projectId": launch.to_string(),
                "member": {
                    "id": bob.user_id().unwrap().to_string(),
                    "name": "Bob",
                    "email": "bob@example.com",
                },
                "oldRole": "guest",
                "newRole": "member",
            }],
            "nextCursor": null,
        })
    );
    assert_eq!(
        app.call(Method::GET, &log, "mallory", None).await.0,
        StatusCode::NOT_FOUND
    );
}
