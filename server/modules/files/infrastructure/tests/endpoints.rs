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
use files_infrastructure::{FileEndpoints, Files};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use shared_application::{Committed, Db};
use shared_domain::{Actor, ProjectRole};
use shared_infrastructure::kratos::Identity;
use shared_infrastructure::{ApiError, Authenticator, KratosClient};
use tower::ServiceExt;
use uuid::Uuid;

use common::{add_project_member, build_file_service, create_named_user, create_project, create_user};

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
    files: Files,
    actors: Arc<HashMap<Uuid, Actor>>,
}

impl FromRef<TestState> for Files {
    fn from_ref(state: &TestState) -> Self {
        state.files.clone()
    }
}

impl FromRef<TestState> for Db {
    fn from_ref(state: &TestState) -> Self {
        state.db.clone()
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
    _workspaces: tempfile::TempDir,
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

        let workspaces = tempfile::tempdir().unwrap();
        let state = TestState {
            db,
            kratos: KratosClient::new(&kratos_url).unwrap(),
            files: build_file_service(workspaces.path()),
            actors: Arc::new(actors),
        };
        Self {
            router: Router::new()
                .nest("/api", FileEndpoints::build_router())
                .with_state(state),
            _workspaces: workspaces,
        }
    }

    async fn send_bytes(&self, method: Method, uri: &str, token: &str, body: &'static [u8]) -> Response {
        let request = Request::builder()
            .method(method)
            .uri(uri)
            .header("x-session-token", token)
            .body(Body::from(body))
            .unwrap();
        self.router.clone().oneshot(request).await.unwrap()
    }

    async fn fetch_range(&self, uri: &str, token: &str, range: &str) -> Response {
        let request = Request::builder()
            .uri(uri)
            .header("x-session-token", token)
            .header("range", range)
            .body(Body::empty())
            .unwrap();
        self.router.clone().oneshot(request).await.unwrap()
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
async fn files_are_uploaded_listed_downloaded_moved_and_removed(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_named_user(&db, "Alice").await;
    let gus = create_named_user(&db, "Gus").await;
    let mallory = create_user(&db).await;
    let id = create_project(&db, alice, "Q3").await;
    add_project_member(&db, id, gus, ProjectRole::Guest).await;
    let app = TestApp::start(db, &[("alice", alice), ("gus", gus), ("mallory", mallory)]).await;
    let files = format!("/api/projects/{id}/files");
    let content = format!("{files}/content");

    let upload = app
        .send_bytes(
            Method::PUT,
            &format!("{content}?path=plán%20Q3.txt"),
            "alice",
            b"hello",
        )
        .await;
    assert_eq!(upload.status(), StatusCode::CREATED);
    let entry: Value =
        serde_json::from_slice(&upload.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(entry["path"], "plán Q3.txt");
    assert_eq!(entry["owner"], "members");
    assert_eq!(entry["createdBy"], "Alice");
    assert_eq!(entry["name"], "plán Q3.txt");
    assert_eq!(entry["kind"], "file");
    assert_eq!(entry["size"], 5);

    let again = app
        .send_bytes(
            Method::PUT,
            &format!("{content}?path=plán%20Q3.txt"),
            "alice",
            b"hello",
        )
        .await;
    assert_eq!(again.status(), StatusCode::CONFLICT);
    let too_large = app
        .send_bytes(Method::PUT, &format!("{content}?path=big.bin"), "alice", &[0; 65])
        .await;
    assert_eq!(too_large.status(), StatusCode::PAYLOAD_TOO_LARGE);
    let by_guest = app
        .send_bytes(Method::PUT, &format!("{content}?path=g.txt"), "gus", b"hello")
        .await;
    assert_eq!(by_guest.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        app.call(Method::GET, &format!("{files}?path=../etc"), "alice", None)
            .await,
        (StatusCode::BAD_REQUEST, json!({ "code": "invalid_path" }))
    );
    assert_eq!(
        app.call(Method::GET, &files, "mallory", None).await.0,
        StatusCode::NOT_FOUND
    );

    let (status, root) = app.call(Method::GET, &files, "gus", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(root["entries"][0]["name"], "plán Q3.txt");
    assert_eq!(root["entries"][0]["kind"], "file");
    assert_eq!(root["entries"][0]["opensInBrowser"], true);
    assert_eq!(root["truncated"], false);
    assert_eq!(root["protectsUploads"], true);

    let download = app
        .send_bytes(Method::GET, &format!("{content}?path=plán%20Q3.txt"), "gus", b"")
        .await;
    assert_eq!(download.status(), StatusCode::OK);
    let headers = download.headers();
    assert_eq!(headers["content-type"], "application/octet-stream");
    assert_eq!(headers["content-length"], "5");
    assert_eq!(headers["x-content-type-options"], "nosniff");
    assert_eq!(headers["content-security-policy"], "sandbox");
    assert_eq!(
        headers["content-disposition"],
        "attachment; filename=\"pl_n Q3.txt\"; filename*=UTF-8''pl%C3%A1n%20Q3.txt"
    );
    assert_eq!(
        &download.into_body().collect().await.unwrap().to_bytes()[..],
        b"hello"
    );

    let shown = app
        .send_bytes(
            Method::GET,
            &format!("{content}?path=plán%20Q3.txt&inline=true"),
            "gus",
            b"",
        )
        .await;
    let headers = shown.headers();
    assert_eq!(headers["content-type"], "text/plain; charset=utf-8");
    assert_eq!(headers["content-security-policy"], "sandbox");
    assert!(
        headers["content-disposition"]
            .to_str()
            .unwrap()
            .starts_with("inline; ")
    );
    let part = app
        .fetch_range(
            &format!("{content}?path=plán%20Q3.txt&inline=true"),
            "gus",
            "bytes=1-3",
        )
        .await;
    assert_eq!(part.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(part.headers()["content-range"], "bytes 1-3/5");
    assert_eq!(part.headers()["content-length"], "3");
    assert_eq!(&part.into_body().collect().await.unwrap().to_bytes()[..], b"ell");
    let beyond = app
        .fetch_range(&format!("{content}?path=plán%20Q3.txt"), "gus", "bytes=9-")
        .await;
    assert_eq!(beyond.status(), StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(beyond.headers()["content-range"], "bytes */5");

    let (status, dir) = app
        .call(
            Method::POST,
            &format!("{files}/directories"),
            "alice",
            Some(json!({ "path": "reports" })),
        )
        .await;
    assert_eq!((status, &dir["kind"]), (StatusCode::CREATED, &json!("directory")));
    assert_eq!(dir["createdBy"], "Alice");
    let (status, moved) = app
        .call(
            Method::POST,
            &format!("{files}/moves"),
            "alice",
            Some(json!({ "from": "plán Q3.txt", "to": "reports/plán.txt" })),
        )
        .await;
    assert_eq!(
        (status, &moved["path"]),
        (StatusCode::OK, &json!("reports/plán.txt"))
    );
    assert_eq!(
        app.call(Method::GET, &format!("{files}/sizes"), "gus", None)
            .await,
        (
            StatusCode::OK,
            json!({ "folders": [{ "path": "reports", "size": 5, "complete": true }] })
        )
    );
    assert_eq!(
        app.call(Method::DELETE, &format!("{files}?path=reports"), "alice", None)
            .await
            .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        app.call(
            Method::GET,
            &format!("{content}?path=reports/plán.txt"),
            "alice",
            None
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
}
