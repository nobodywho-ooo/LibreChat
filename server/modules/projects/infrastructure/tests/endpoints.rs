#![allow(clippy::unwrap_used)]

mod common;

use std::collections::HashMap;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{FromRef, State};
use axum::http::{HeaderMap, Method, Request, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use http_body_util::BodyExt;
use projects_infrastructure::{ProjectEndpoints, Projects};
use serde_json::{Value, json};
use shared_application::{Committed, Db};
use shared_domain::Actor;
use shared_infrastructure::kratos::Identity;
use shared_infrastructure::{ApiError, Authenticator, KratosClient};
use tower::ServiceExt;
use uuid::Uuid;

use common::{build_project_service, create_named_user, create_user};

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
    projects: Projects,
    actors: Arc<HashMap<Uuid, Actor>>,
}

impl FromRef<TestState> for Db {
    fn from_ref(state: &TestState) -> Self {
        state.db.clone()
    }
}

impl FromRef<TestState> for Projects {
    fn from_ref(state: &TestState) -> Self {
        state.projects.clone()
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
            projects: build_project_service(),
            actors: Arc::new(actors),
        };
        Self {
            router: Router::new()
                .nest("/api", ProjectEndpoints::build_router())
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
async fn a_project_is_created_edited_listed_and_deleted(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_named_user(&db, "Alice").await;
    let mallory = create_user(&db).await;
    let app = TestApp::start(db, &[("alice", alice), ("mallory", mallory)]).await;

    let body = json!({ "name": " Launch ", "instructions": "Answer in Czech." });
    let (status, created) = app.call(Method::POST, "/api/projects", "alice", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED);
    let id = created["project"]["id"].as_str().unwrap().to_owned();
    assert_eq!(created["project"]["name"], "Launch");
    assert_eq!(created["project"]["role"], "admin");
    assert_eq!(created["project"]["version"], 1);
    assert_eq!(
        created["members"],
        json!([{
            "userId": alice.user_id().unwrap().to_string(),
            "role": "admin",
            "name": "Alice",
            "email": "alice@example.com",
        }])
    );

    let duplicate = json!({ "name": "LAUNCH" });
    assert_eq!(
        app.call(Method::POST, "/api/projects", "alice", Some(duplicate))
            .await,
        (StatusCode::CONFLICT, json!({ "code": "project_name_taken" }))
    );
    assert_eq!(
        app.call(
            Method::POST,
            "/api/projects",
            "alice",
            Some(json!({ "name": " " }))
        )
        .await,
        (StatusCode::BAD_REQUEST, json!({ "code": "invalid_project_name" }))
    );

    let project = format!("/api/projects/{id}");
    let edit = json!({ "version": 1, "description": "Spring release" });
    let (status, edited) = app.call(Method::PATCH, &project, "alice", Some(edit)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(edited["project"]["description"], "Spring release");
    assert_eq!(edited["project"]["instructions"], "Answer in Czech.");
    assert_eq!(edited["project"]["version"], 2);

    let stale = json!({ "version": 1, "name": "Relaunch" });
    assert_eq!(
        app.call(Method::PATCH, &project, "alice", Some(stale)).await,
        (StatusCode::CONFLICT, json!({ "code": "conflict" }))
    );
    assert_eq!(
        app.call(Method::GET, &project, "mallory", None).await.0,
        StatusCode::NOT_FOUND
    );

    let (status, page) = app.call(Method::GET, "/api/projects", "alice", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(page["projects"][0]["id"], id.as_str());
    assert_eq!(page["projects"][0]["conversationCount"], 0);
    assert_eq!(page["nextCursor"], Value::Null);

    assert_eq!(
        app.call(Method::DELETE, &project, "alice", None).await,
        (StatusCode::BAD_REQUEST, json!({ "code": "invalid_delete_mode" }))
    );
    let delete = format!("{project}?conversations=archive");
    assert_eq!(
        app.call(Method::DELETE, &delete, "alice", None).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        app.call(Method::GET, &project, "alice", None).await.0,
        StatusCode::NOT_FOUND
    );
}

#[sqlx::test(migrations = "../../../migrations")]
async fn admins_add_promote_and_remove_members(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_named_user(&db, "Alice").await;
    let bob = create_named_user(&db, "Bob").await;
    let app = TestApp::start(db, &[("alice", alice), ("bob", bob)]).await;
    let bob_id = bob.user_id().unwrap().to_string();

    let (_, created) = app
        .call(
            Method::POST,
            "/api/projects",
            "alice",
            Some(json!({ "name": "Launch" })),
        )
        .await;
    let id = created["project"]["id"].as_str().unwrap().to_owned();
    let members = format!("/api/projects/{id}/members");
    let bob_member = format!("{members}/{bob_id}");
    let alice_member = format!("{members}/{}", alice.user_id().unwrap());

    let add = json!({ "userId": bob_id, "role": "guest" });
    let (status, added) = app.call(Method::POST, &members, "alice", Some(add.clone())).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(added["members"][1]["userId"], bob_id.as_str());
    assert_eq!(added["members"][1]["role"], "guest");
    assert_eq!(
        app.call(Method::POST, &members, "alice", Some(add)).await,
        (StatusCode::CONFLICT, json!({ "code": "already_member" }))
    );
    let unknown = json!({ "userId": Uuid::now_v7(), "role": "guest" });
    assert_eq!(
        app.call(Method::POST, &members, "alice", Some(unknown)).await,
        (StatusCode::BAD_REQUEST, json!({ "code": "unknown_user" }))
    );

    assert_eq!(
        app.call(Method::DELETE, &alice_member, "bob", None).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        app.call(Method::DELETE, &alice_member, "alice", None).await,
        (StatusCode::CONFLICT, json!({ "code": "last_admin" }))
    );

    let promote = json!({ "role": "admin" });
    let (status, promoted) = app.call(Method::PATCH, &bob_member, "alice", Some(promote)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(promoted["members"][1]["role"], "admin");

    assert_eq!(
        app.call(Method::DELETE, &alice_member, "bob", None).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        app.call(Method::DELETE, &alice_member, "bob", None).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        app.call(Method::GET, &format!("/api/projects/{id}"), "alice", None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
}
