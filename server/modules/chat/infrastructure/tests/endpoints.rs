#![allow(clippy::unwrap_used)]

mod common;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::{FromRef, State};
use axum::http::{HeaderMap, Method, Request, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use chat_application::{HarnessRunService, StartHarnessRun};
use chat_domain::{HarnessResult, HarnessRunId};
use chat_infrastructure::{
    Chat, ChatEndpoints, PgConversationRepository, PgHarnessRunRepository, WebSearchClient,
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use shared_application::{Committed, Db};
use shared_domain::{Actor, ProjectId};
use shared_infrastructure::kratos::Identity;
use shared_infrastructure::{ApiError, Authenticator, KratosClient, WebSearchConfig};
use tower::ServiceExt;
use uuid::Uuid;

use common::fake_vllm::FakeVllm;
use common::{FakeModel, build_first_message, build_turn_service, create_project_with, create_user, start};

const REPLY: &str = concat!(
    "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"Easy.\"}}]}\n\n",
    "data: {\"choices\":[{\"delta\":{\"content\":\"Hello \"}}]}\n\n",
    "data: {\"choices\":[{\"delta\":{\"content\":\"there!\"}}]}\n\n",
    "data: [DONE]\n\n",
);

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

async fn start_server(app: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    url
}

#[derive(Clone)]
struct TestState {
    db: Db,
    kratos: KratosClient,
    chat: Chat,
    actors: Arc<HashMap<Uuid, Actor>>,
}

impl FromRef<TestState> for Db {
    fn from_ref(state: &TestState) -> Self {
        state.db.clone()
    }
}

impl FromRef<TestState> for Chat {
    fn from_ref(state: &TestState) -> Self {
        state.chat.clone()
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
    vllm: FakeVllm,
    projects: HashMap<String, ProjectId>,
}

impl TestApp {
    async fn start(db: Db, users: &[(&str, Actor)]) -> Self {
        let identities: Vec<(String, Uuid, Actor)> = users
            .iter()
            .map(|(token, actor)| ((*token).to_owned(), Uuid::now_v7(), *actor))
            .collect();
        let sessions: HashMap<String, Uuid> = identities.iter().map(|(t, id, _)| (t.clone(), *id)).collect();
        let actors: HashMap<Uuid, Actor> = identities.iter().map(|(_, id, a)| (*id, *a)).collect();

        let kratos_url = start_server(
            Router::new()
                .route("/sessions/whoami", get(serve_whoami))
                .with_state(Arc::new(sessions)),
        )
        .await;
        let vllm = FakeVllm::start(None, REPLY).await;
        let mut projects = HashMap::new();
        for (token, _, actor) in &identities {
            projects.insert(
                token.clone(),
                create_project_with(&db, &[(*actor, "member")]).await,
            );
        }

        let state = TestState {
            chat: Chat::new(
                db.clone(),
                vllm.connect(None),
                Some(Self::build_web_search()),
                None,
                None,
                None,
            ),
            db,
            kratos: KratosClient::new(&kratos_url).unwrap(),
            actors: Arc::new(actors),
        };
        Self {
            router: Router::new()
                .nest("/api", ChatEndpoints::build_router())
                .with_state(state),
            vllm,
            projects,
        }
    }

    fn build_web_search() -> WebSearchClient {
        WebSearchClient::new(&WebSearchConfig {
            serper_api_url: "http://127.0.0.1:9".into(),
            serper_api_key: "unused".into(),
            firecrawl_api_url: None,
            firecrawl_api_key: None,
            jina_api_url: None,
            jina_api_key: None,
            max_content_length: 400_000,
            chunk_size: 1500,
            chunk_overlap: 100,
        })
        .unwrap()
    }

    async fn wait_for_reply(&self, conversation_id: &str) {
        let stream = self
            .send(
                Method::GET,
                &format!("/api/conversations/{conversation_id}/generation"),
                "alice",
                None,
            )
            .await;
        read_sse_events(stream, usize::MAX).await;
    }

    async fn send(&self, method: Method, uri: &str, token: &str, mut body: Option<Value>) -> Response {
        if let (true, Some(Value::Object(fields))) = (uri == "/api/turns", body.as_mut())
            && !fields.contains_key("conversationId")
            && !fields.contains_key("projectId")
            && let Some(project) = self.projects.get(token)
        {
            fields.insert("projectId".into(), json!(project.to_string()));
        }
        let request = Request::builder()
            .method(method)
            .uri(uri)
            .header("x-session-token", token)
            .header("content-type", "application/json")
            .body(body.map_or_else(Body::empty, |b| Body::from(b.to_string())))
            .unwrap();
        self.router.clone().oneshot(request).await.unwrap()
    }

    async fn call(&self, method: Method, uri: &str, token: &str, body: Option<Value>) -> (StatusCode, Value) {
        let response = self.send(method, uri, token, body).await;
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }
}

async fn read_sse_events(response: Response, wanted: usize) -> Vec<(String, Value)> {
    let mut body = response.into_body();
    let mut buffer = String::new();
    let mut events = Vec::new();
    while events.len() < wanted {
        let Some(frame) = tokio::time::timeout(Duration::from_secs(5), body.frame())
            .await
            .unwrap()
        else {
            break;
        };
        if let Ok(data) = frame.unwrap().into_data() {
            buffer.push_str(std::str::from_utf8(&data).unwrap());
        }
        while let Some(end) = buffer.find("\n\n") {
            let block: String = buffer.drain(..end + 2).collect();
            let mut name = String::from("message");
            let mut data = None;
            for line in block.lines() {
                if let Some(value) = line.strip_prefix("event: ") {
                    name = value.to_owned();
                } else if let Some(value) = line.strip_prefix("data: ") {
                    data = Some(serde_json::from_str(value).unwrap());
                }
            }
            if let Some(data) = data {
                events.push((name, data));
            }
        }
    }
    events
}

fn describe_frame(frame: &Value) -> String {
    ["created", "final"]
        .into_iter()
        .find(|key| frame.get(key).is_some())
        .map_or_else(|| frame["event"].as_str().unwrap().to_owned(), str::to_owned)
}

#[sqlx::test(migrations = "../../../migrations")]
async fn a_turn_streams_its_reply_and_lands_in_the_conversation(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let app = TestApp::start(db, &[("alice", alice)]).await;
    let events = app.send(Method::GET, "/api/events", "alice", None).await;
    let events = tokio::spawn(read_sse_events(events, 4));

    let (status, started) = app
        .call(
            Method::POST,
            "/api/turns",
            "alice",
            Some(json!({ "messageId": Uuid::now_v7(), "text": "Hi!" })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let id = started["conversationId"].as_str().unwrap().to_owned();

    let stream = app
        .send(
            Method::GET,
            &format!("/api/conversations/{id}/generation"),
            "alice",
            None,
        )
        .await;
    assert_eq!(stream.status(), StatusCode::OK);
    let frames: Vec<String> = read_sse_events(stream, usize::MAX)
        .await
        .iter()
        .map(|(_, frame)| describe_frame(frame))
        .collect();
    assert_eq!(
        frames,
        [
            "created",
            "on_run_step",
            "on_reasoning_delta",
            "on_run_step",
            "on_message_delta",
            "on_message_delta",
            "title",
            "final"
        ]
    );

    let pushed: Vec<Value> = events.await.unwrap().into_iter().map(|(_, e)| e).collect();
    assert_eq!(
        pushed
            .iter()
            .map(|e| e["type"].as_str().unwrap())
            .collect::<Vec<_>>(),
        [
            "conversation_created",
            "generation_started",
            "title_set",
            "generation_finished"
        ]
    );
    assert!(pushed.iter().all(|e| e["conversationId"] == id));

    let (_, list) = app.call(Method::GET, "/api/conversations", "alice", None).await;
    assert_eq!(list["conversations"][0]["conversationId"], id);
    assert_eq!(list["conversations"][0]["title"], "Greeting");
    assert_eq!(list["conversations"][0]["generating"], false);
    assert_eq!(list["nextCursor"], Value::Null);

    let (status, detail) = app
        .call(Method::GET, &format!("/api/conversations/{id}"), "alice", None)
        .await;
    assert_eq!(status, StatusCode::OK);
    let messages = detail["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[1]["text"], "Hello there!");
    assert_eq!(messages[1]["parentMessageId"], messages[0]["messageId"]);
    assert!(messages.iter().all(|m| m["createdAt"].is_string()));
}

#[sqlx::test(migrations = "../../../migrations")]
async fn strangers_cannot_see_stream_rename_or_delete(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let bob = create_user(&db).await;
    let app = TestApp::start(db, &[("alice", alice), ("bob", bob)]).await;
    let (_, started) = app
        .call(
            Method::POST,
            "/api/turns",
            "alice",
            Some(json!({ "messageId": Uuid::now_v7(), "text": "Hi!" })),
        )
        .await;
    let conversation = format!(
        "/api/conversations/{}",
        started["conversationId"].as_str().unwrap()
    );

    assert_eq!(
        app.call(Method::GET, &conversation, "bob", None).await.0,
        StatusCode::NOT_FOUND
    );
    let generation = format!("{conversation}/generation");
    assert_eq!(
        app.send(Method::GET, &generation, "bob", None).await.status(),
        StatusCode::NOT_FOUND
    );
    let rename = Some(json!({ "title": "Mine now" }));
    assert_eq!(
        app.call(Method::PATCH, &conversation, "bob", rename).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        app.call(Method::DELETE, &conversation, "bob", None).await.0,
        StatusCode::NOT_FOUND
    );
    let (_, list) = app.call(Method::GET, "/api/conversations", "bob", None).await;
    assert_eq!(list["conversations"], json!([]));
    assert_eq!(
        app.call(Method::GET, "/api/conversations", "nobody", None)
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
}

#[sqlx::test(migrations = "../../../migrations")]
async fn the_owner_renames_and_deletes(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let app = TestApp::start(db, &[("alice", alice)]).await;
    let (_, started) = app
        .call(
            Method::POST,
            "/api/turns",
            "alice",
            Some(json!({ "messageId": Uuid::now_v7(), "text": "Hi!" })),
        )
        .await;
    let id = started["conversationId"].as_str().unwrap();
    let conversation = format!("/api/conversations/{id}");
    read_sse_events(
        app.send(Method::GET, &format!("{conversation}/generation"), "alice", None)
            .await,
        usize::MAX,
    )
    .await;

    let (status, renamed) = app
        .call(
            Method::PATCH,
            &conversation,
            "alice",
            Some(json!({ "title": "  Plans  " })),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(renamed["title"], "Plans");
    let (_, detail) = app.call(Method::GET, &conversation, "alice", None).await;
    assert_eq!(detail["conversation"]["title"], "Plans");

    assert_eq!(
        app.call(Method::DELETE, &conversation, "alice", None).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        app.call(Method::GET, &conversation, "alice", None).await.0,
        StatusCode::NOT_FOUND
    );
}

#[sqlx::test(migrations = "../../../migrations")]
async fn bad_input_is_rejected_with_a_code(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let app = TestApp::start(db, &[("alice", alice)]).await;

    let empty = json!({ "messageId": Uuid::now_v7(), "text": "   " });
    let (status, body) = app.call(Method::POST, "/api/turns", "alice", Some(empty)).await;
    assert_eq!(
        (status, body),
        (StatusCode::BAD_REQUEST, json!({ "code": "invalid_message" }))
    );

    let orphan = json!({ "messageId": Uuid::now_v7(), "parentMessageId": Uuid::now_v7(), "text": "Hi" });
    let (status, body) = app.call(Method::POST, "/api/turns", "alice", Some(orphan)).await;
    assert_eq!(
        (status, body),
        (StatusCode::BAD_REQUEST, json!({ "code": "parent_not_found" }))
    );

    let (status, body) = app
        .call(Method::GET, "/api/conversations?cursor=nonsense", "alice", None)
        .await;
    assert_eq!(
        (status, body),
        (StatusCode::BAD_REQUEST, json!({ "code": "invalid_cursor" }))
    );
}

#[sqlx::test(migrations = "../../../migrations")]
async fn pages_follow_the_cursor(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let app = TestApp::start(db, &[("alice", alice)]).await;
    let mut started = Vec::new();
    for _ in 0..3 {
        let (_, body) = app
            .call(
                Method::POST,
                "/api/turns",
                "alice",
                Some(json!({ "messageId": Uuid::now_v7(), "text": "Hi" })),
            )
            .await;
        started.push(body["conversationId"].as_str().unwrap().to_owned());
    }
    started.reverse();

    let (_, first) = app
        .call(Method::GET, "/api/conversations?limit=2", "alice", None)
        .await;
    let cursor = first["nextCursor"].as_str().unwrap();
    let (_, second) = app
        .call(
            Method::GET,
            &format!("/api/conversations?limit=2&cursor={cursor}"),
            "alice",
            None,
        )
        .await;

    let ids: Vec<&str> = first["conversations"]
        .as_array()
        .unwrap()
        .iter()
        .chain(second["conversations"].as_array().unwrap())
        .map(|c| c["conversationId"].as_str().unwrap())
        .collect();
    assert_eq!(ids, started);
    assert_eq!(second["nextCursor"], Value::Null);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn a_reply_is_rated_and_the_rating_comes_back_with_the_conversation(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let app = TestApp::start(db, &[("alice", alice)]).await;
    let (_, started) = app
        .call(
            Method::POST,
            "/api/turns",
            "alice",
            Some(json!({ "messageId": Uuid::now_v7(), "text": "Hi!" })),
        )
        .await;
    let id = started["conversationId"].as_str().unwrap().to_owned();
    let stream = app
        .send(
            Method::GET,
            &format!("/api/conversations/{id}/generation"),
            "alice",
            None,
        )
        .await;
    read_sse_events(stream, usize::MAX).await;
    let (_, detail) = app
        .call(Method::GET, &format!("/api/conversations/{id}"), "alice", None)
        .await;
    let user_message_id = detail["messages"][0]["messageId"].as_str().unwrap().to_owned();
    let reply_id = detail["messages"][1]["messageId"].as_str().unwrap().to_owned();
    let feedback_uri = |message_id: &str| format!("/api/conversations/{id}/messages/{message_id}/feedback");
    let rating = json!({ "rating": "thumbsDown", "tag": "inaccurate", "text": "wrong year" });

    let (status, body) = app
        .call(
            Method::PUT,
            &feedback_uri(&reply_id),
            "alice",
            Some(json!({ "feedback": rating })),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({ "conversationId": id, "messageId": reply_id, "feedback": rating })
    );
    let (_, detail) = app
        .call(Method::GET, &format!("/api/conversations/{id}"), "alice", None)
        .await;
    assert_eq!(detail["messages"][1]["feedback"], rating);
    assert_eq!(detail["messages"][0].get("feedback"), None);

    let (status, body) = app
        .call(Method::PUT, &feedback_uri(&reply_id), "alice", Some(json!({})))
        .await;
    assert_eq!((status, &body["feedback"]), (StatusCode::OK, &Value::Null));
    let (_, detail) = app
        .call(Method::GET, &format!("/api/conversations/{id}"), "alice", None)
        .await;
    assert_eq!(detail["messages"][1].get("feedback"), None);

    let mismatched = json!({ "feedback": { "rating": "thumbsUp", "tag": "inaccurate" } });
    let (status, body) = app
        .call(Method::PUT, &feedback_uri(&reply_id), "alice", Some(mismatched))
        .await;
    assert_eq!(
        (status, body),
        (StatusCode::BAD_REQUEST, json!({ "code": "invalid_feedback" }))
    );

    let (status, body) = app
        .call(
            Method::PUT,
            &feedback_uri(&user_message_id),
            "alice",
            Some(json!({ "feedback": rating })),
        )
        .await;
    assert_eq!(
        (status, body),
        (StatusCode::BAD_REQUEST, json!({ "code": "message_not_rateable" }))
    );
}

#[sqlx::test(migrations = "../../../migrations")]
async fn web_search_is_offered_to_the_model_only_when_the_turn_asks_for_it(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let app = TestApp::start(db, &[("alice", alice)]).await;

    for (tools, offered) in [(json!(["web_search"]), true), (json!([]), false)] {
        let (status, started) = app
            .call(
                Method::POST,
                "/api/turns",
                "alice",
                Some(json!({ "messageId": Uuid::now_v7(), "text": "Hi!", "tools": tools })),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED);
        app.wait_for_reply(started["conversationId"].as_str().unwrap())
            .await;

        let request = app.vllm.take_last_reply_request();
        assert_eq!(request.get("tools").is_some(), offered);
    }
}

#[sqlx::test(migrations = "../../../migrations")]
async fn an_unknown_tool_is_rejected(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let app = TestApp::start(db, &[("alice", alice)]).await;

    let (status, body) = app
        .call(
            Method::POST,
            "/api/turns",
            "alice",
            Some(json!({ "messageId": Uuid::now_v7(), "text": "Hi!", "tools": ["delete_everything"] })),
        )
        .await;
    assert_eq!(
        (status, body),
        (StatusCode::BAD_REQUEST, json!({ "code": "unknown_tool" }))
    );
}

#[sqlx::test(migrations = "../../../migrations")]
async fn a_conversation_moves_between_projects_but_never_out_of_them(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let project = create_project_with(&db, &[(alice, "admin")]).await;
    let app = TestApp::start(db, &[("alice", alice)]).await;
    let body = json!({ "messageId": Uuid::now_v7(), "text": "Hi" });
    let (_, started) = app.call(Method::POST, "/api/turns", "alice", Some(body)).await;
    let id = started["conversationId"].as_str().unwrap().to_owned();
    app.wait_for_reply(&id).await;
    let uri = format!("/api/projects/conversations/{id}");

    let (status, moved) = app
        .call(
            Method::PUT,
            &uri,
            "alice",
            Some(json!({ "projectId": project.0 })),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(moved["conversation"]["conversationId"], id.as_str());
    assert_eq!(moved["previousProjectId"], app.projects["alice"].to_string());
    assert_eq!(moved["projectId"], project.0.to_string());

    let out = app
        .call(Method::PUT, &uri, "alice", Some(json!({ "projectId": null })))
        .await;
    assert_eq!(
        out,
        (StatusCode::BAD_REQUEST, json!({ "code": "project_required" }))
    );
}

#[sqlx::test(migrations = "../../../migrations")]
async fn a_chat_started_in_a_project_is_listed_under_it(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let project = create_project_with(&db, &[(alice, "admin")]).await;
    let app = TestApp::start(db, &[("alice", alice)]).await;
    let body = json!({ "messageId": Uuid::now_v7(), "text": "Hi", "projectId": project.0 });
    let (status, started) = app.call(Method::POST, "/api/turns", "alice", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED);
    let id = started["conversationId"].as_str().unwrap().to_owned();
    app.wait_for_reply(&id).await;
    let (_, elsewhere) = app
        .call(
            Method::POST,
            "/api/turns",
            "alice",
            Some(json!({ "messageId": Uuid::now_v7(), "text": "Elsewhere" })),
        )
        .await;
    app.wait_for_reply(elsewhere["conversationId"].as_str().unwrap())
        .await;
    let outside = app
        .call(
            Method::POST,
            "/api/turns",
            "alice",
            Some(json!({ "messageId": Uuid::now_v7(), "text": "Nowhere", "projectId": null, "conversationId": null })),
        )
        .await;

    let listed = |query: String| {
        let app = &app;
        async move {
            let (status, page) = app
                .call(Method::GET, &format!("/api/conversations{query}"), "alice", None)
                .await;
            assert_eq!(status, StatusCode::OK);
            page["conversations"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| (c["conversationId"].clone(), c["chatProjectId"].clone()))
                .collect::<Vec<_>>()
        }
    };
    let in_project = (json!(id), json!(project.0.to_string()));
    assert_eq!(listed(format!("?projectId={}", project.0)).await, [in_project]);
    assert_eq!(
        outside,
        (StatusCode::BAD_REQUEST, json!({ "code": "project_required" }))
    );
    assert_eq!(listed(String::new()).await.len(), 2);
    assert_eq!(
        app.call(Method::GET, "/api/conversations?projectId=nope", "alice", None)
            .await,
        (StatusCode::BAD_REQUEST, json!({ "code": "invalid_project_id" }))
    );
}

#[sqlx::test(migrations = "../../../migrations")]
async fn participants_follow_answer_and_stop_a_harness_run_and_strangers_see_nothing(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let bob = create_user(&db).await;
    let project = create_project_with(&db, &[(alice, "member")]).await;
    let turns = build_turn_service(FakeModel::replying(Vec::new()));
    let conversation = start(&db, &turns, alice, build_first_message("Hi"))
        .await
        .conversation_id;
    let mut tx = db.write(Actor::System).await.unwrap();
    let started = HarnessRunService::new(PgHarnessRunRepository, PgConversationRepository)
        .start(
            &mut tx,
            StartHarnessRun {
                id: HarnessRunId::new(),
                started_by: alice.user_id().unwrap(),
                conversation_id: conversation,
                project_id: project,
                harness: "hello".into(),
                inputs: "{}".into(),
                allowed_tools: Vec::new(),
            },
        )
        .await
        .unwrap();
    let runs = HarnessRunService::new(PgHarnessRunRepository, PgConversationRepository);
    runs.record_progress(&mut tx, started.run.id(), "reading".into(), Some(10), None)
        .await
        .unwrap();
    runs.record_progress(
        &mut tx,
        started.run.id(),
        "reading".into(),
        Some(40),
        Some("12 pages".into()),
    )
    .await
    .unwrap();
    runs.ask(&mut tx, started.run.id(), "What should I say?".into())
        .await
        .unwrap();
    let finished = runs
        .start(
            &mut tx,
            StartHarnessRun {
                id: HarnessRunId::new(),
                started_by: alice.user_id().unwrap(),
                conversation_id: conversation,
                project_id: project,
                harness: "report".into(),
                inputs: "{}".into(),
                allowed_tools: Vec::new(),
            },
        )
        .await
        .unwrap();
    runs.finish(
        &mut tx,
        finished.run.id(),
        HarnessResult {
            summary: "Wrote it.".into(),
            outputs: vec!["/workspace/outputs/report.docx".into(), "/tmp/scratch.txt".into()],
            open_questions: Vec::new(),
        },
    )
    .await
    .unwrap();
    let run = tx.commit(started.run.id()).await.unwrap().into_inner();
    let app = TestApp::start(db, &[("alice", alice), ("bob", bob)]).await;
    let list = format!("/api/conversations/{conversation}/harness-runs");
    let url = format!("{list}/{run}");
    let cancel = format!("{url}/cancel");
    let answer = format!("{url}/answer");

    let in_list = app.call(Method::GET, "/api/conversations", "alice", None).await;
    let events = app.send(Method::GET, "/api/events", "alice", None).await;
    let events = tokio::spawn(read_sse_events(events, 1));
    let shown = app.call(Method::GET, &list, "alice", None).await;
    let unseen = app.call(Method::GET, &list, "bob", None).await;
    let harnesses = format!("/api/projects/{project}/harnesses");
    let offered = app.call(Method::GET, &harnesses, "alice", None).await;
    let offered_to_stranger = app.call(Method::GET, &harnesses, "bob", None).await;
    let answered_by_stranger = app
        .call(Method::POST, &answer, "bob", Some(json!({ "text": "Hi" })))
        .await;
    let blank = app
        .call(Method::POST, &answer, "alice", Some(json!({ "text": "  " })))
        .await;
    let answered = app
        .call(Method::POST, &answer, "alice", Some(json!({ "text": "Say hi" })))
        .await;
    let answered_again = app
        .call(Method::POST, &answer, "alice", Some(json!({ "text": "Say hi" })))
        .await;
    let threaded = app.call(Method::GET, &list, "alice", None).await;
    let stopped_by_stranger = app.call(Method::POST, &cancel, "bob", None).await;
    let stopped = app.call(Method::POST, &cancel, "alice", None).await;
    let stopped_again = app.call(Method::POST, &cancel, "alice", None).await;

    assert_eq!(shown.0, StatusCode::OK);
    let listed = &shown.1["runs"][0];
    assert_eq!(listed["id"], run.to_string());
    assert_eq!(listed["harness"], "hello");
    assert_eq!(listed["state"], "waiting_for_answer");
    assert_eq!(listed["question"], "What should I say?");
    assert_eq!(listed["projectId"], project.to_string());
    assert_eq!(in_list.1["conversations"][0]["harness"], "waiting_for_answer");
    let told = events.await.unwrap();
    assert_eq!(told[0].1["type"], "harness_changed");
    assert_eq!(told[0].1["conversationId"], conversation.to_string());
    let report = &shown.1["runs"][1];
    assert_eq!(report["result"]["files"], json!(["outputs/report.docx"]));
    assert!(listed["startedBy"].is_string());
    assert!(listed["startedAt"].is_string());
    assert_eq!(unseen, (StatusCode::NOT_FOUND, json!({ "code": "not_found" })));
    assert_eq!(offered, (StatusCode::OK, json!({ "harnesses": [] })));
    assert_eq!(
        offered_to_stranger,
        (StatusCode::NOT_FOUND, json!({ "code": "not_found" }))
    );
    assert_eq!(
        answered_by_stranger,
        (StatusCode::NOT_FOUND, json!({ "code": "not_found" }))
    );
    assert_eq!(
        blank,
        (StatusCode::BAD_REQUEST, json!({ "code": "empty_answer" }))
    );
    assert_eq!(answered.0, StatusCode::NO_CONTENT);
    assert_eq!(
        answered_again,
        (StatusCode::CONFLICT, json!({ "code": "harness_run_state" }))
    );
    assert_eq!(threaded.1["runs"][0]["messages"][0]["detail"], "12 pages");
    let thread: Vec<(Value, Value, bool)> = threaded.1["runs"][0]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|message| {
            (
                message["kind"].clone(),
                message["text"].clone(),
                message["author"].is_string(),
            )
        })
        .collect();
    assert_eq!(
        thread,
        vec![
            (json!("step"), json!("reading"), false),
            (json!("question"), json!("What should I say?"), false),
            (json!("answer"), json!("Say hi"), true),
        ]
    );
    assert_eq!(
        stopped_by_stranger,
        (StatusCode::NOT_FOUND, json!({ "code": "not_found" }))
    );
    assert_eq!(stopped.0, StatusCode::OK);
    assert_eq!(stopped.1["state"], "cancelled");
    assert_eq!(
        stopped_again,
        (StatusCode::CONFLICT, json!({ "code": "harness_run_state" }))
    );
}
