#![allow(clippy::unwrap_used)]

mod common;

use axum::Router;
use axum::body::Body;
use axum::extract::FromRef;
use axum::http::{Method, Request, StatusCode};
use chat_application::{
    HarnessRunKey, HarnessRunService, HarnessRuntime, HarnessStart, SkillCatalog, StartHarnessRun,
};
use chat_domain::{ConversationId, HarnessEntry, HarnessResult, HarnessRunId, HarnessSpec, HarnessState};
use chat_infrastructure::{
    Chat, FsSkillCatalog, HarnessRunEndpoints, PgHarnessRunRepository, SandboxHarnessRuntime, VllmClient,
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use shared_application::Db;
use shared_domain::{Actor, ProjectId};
use tower::ServiceExt;

use common::{
    FakeModel, FakeSandbox, build_first_message, build_turn_service, create_project_with, create_user, start,
};

#[derive(Clone)]
struct TestState {
    db: Db,
    chat: Chat,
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

struct TestApp {
    db: Db,
    router: Router,
    alice: Actor,
    conversation: ConversationId,
    project: ProjectId,
}

impl TestApp {
    async fn start(pool: sqlx::PgPool) -> Self {
        let db = Db::from_pool(pool);
        let alice = create_user(&db).await;
        let project = create_project_with(&db, &[(alice, "member")]).await;
        let turns = build_turn_service(FakeModel::replying(Vec::new()));
        let conversation = start(&db, &turns, alice, build_first_message("Hi"))
            .await
            .conversation_id;
        let model = VllmClient::new("http://127.0.0.1:9", None, "unused").unwrap();
        let state = TestState {
            db: db.clone(),
            chat: Chat::new(db.clone(), model, None, None, None, None),
        };
        Self {
            db,
            router: Router::new()
                .nest("/api", HarnessRunEndpoints::build_router())
                .with_state(state),
            alice,
            conversation,
            project,
        }
    }

    async fn start_run(&self) -> (HarnessRunId, String) {
        let mut tx = self.db.write(Actor::System).await.unwrap();
        let started = HarnessRunService::new(PgHarnessRunRepository)
            .start(
                &mut tx,
                StartHarnessRun {
                    id: HarnessRunId::new(),
                    started_by: self.alice.user_id().unwrap(),
                    conversation_id: self.conversation,
                    project_id: self.project,
                    harness: "hello".into(),
                    inputs: "{}".into(),
                },
            )
            .await
            .unwrap();
        tx.commit((started.run.id(), started.token.0))
            .await
            .unwrap()
            .into_inner()
    }

    async fn call(
        &self,
        method: Method,
        uri: &str,
        token: Option<&str>,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut request = Request::builder()
            .method(method)
            .uri(uri)
            .header("content-type", "application/json");
        if let Some(token) = token {
            request = request.header("x-harness-token", token);
        }
        let request = request
            .body(body.map_or_else(Body::empty, |body| Body::from(body.to_string())))
            .unwrap();
        let response = self.router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }

    async fn find_state(&self, run: HarnessRunId) -> (HarnessState, Option<String>, Option<HarnessResult>) {
        let mut tx = self.db.read(self.alice).await.unwrap();
        let found = HarnessRunService::new(PgHarnessRunRepository)
            .find_in_conversation(&mut tx, self.conversation, run)
            .await
            .unwrap()
            .unwrap();
        let state = (
            found.to_status().state,
            found.to_status().question,
            found.result().cloned(),
        );
        tx.commit(state).await.unwrap().into_inner()
    }

    async fn answer(&self, run: HarnessRunId, text: &str) {
        let mut tx = self.db.write(self.alice).await.unwrap();
        HarnessRunService::new(PgHarnessRunRepository)
            .answer(&mut tx, self.conversation, run, text.into())
            .await
            .unwrap();
        tx.commit(()).await.unwrap().into_inner();
    }
}

#[sqlx::test(migrations = "../../../migrations")]
async fn a_harness_drives_its_run_with_its_token(pool: sqlx::PgPool) {
    let app = TestApp::start(pool).await;
    let (run, token) = app.start_run().await;
    let at = |action: &str| format!("/api/harness-runs/{run}/{action}");
    let shown = app
        .call(
            Method::GET,
            &format!("/api/harness-runs/{run}"),
            Some(&token),
            None,
        )
        .await;
    assert_eq!(
        shown,
        (
            StatusCode::OK,
            json!({ "id": run.to_string(), "harness": "hello", "inputs": {} })
        )
    );

    let progress = app
        .call(
            Method::POST,
            &at("progress"),
            Some(&token),
            Some(json!({ "phase": "greeting", "progress": 30 })),
        )
        .await;
    let asked = app
        .call(
            Method::POST,
            &at("ask"),
            Some(&token),
            Some(json!({ "question": "What should I say?" })),
        )
        .await;
    let (state, question, _) = app.find_state(run).await;
    let unanswered = app
        .call(Method::GET, &at("answer?wait=0"), Some(&token), None)
        .await;
    app.answer(run, "Hello, world").await;
    let answered = app
        .call(Method::GET, &at("answer?wait=5"), Some(&token), None)
        .await;
    let finished = app
        .call(
            Method::POST,
            &at("finish"),
            Some(&token),
            Some(json!({ "summary": "Said hello.", "outputs": ["/workspace/outputs/hello.txt"] })),
        )
        .await;

    assert_eq!(progress.0, StatusCode::NO_CONTENT);
    assert_eq!(asked.0, StatusCode::NO_CONTENT);
    assert_eq!(state, HarnessState::WaitingForAnswer);
    assert_eq!(question.as_deref(), Some("What should I say?"));
    assert_eq!(unanswered, (StatusCode::OK, json!({ "answer": null })));
    assert_eq!(answered, (StatusCode::OK, json!({ "answer": "Hello, world" })));
    assert_eq!(finished.0, StatusCode::NO_CONTENT);
    assert_eq!(
        app.find_state(run).await,
        (
            HarnessState::Done,
            None,
            Some(HarnessResult {
                summary: "Said hello.".into(),
                outputs: vec!["/workspace/outputs/hello.txt".into()],
                open_questions: Vec::new(),
            })
        )
    );
}

#[sqlx::test(migrations = "../../../migrations")]
async fn a_wrong_token_finds_nothing_and_a_report_out_of_turn_conflicts(pool: sqlx::PgPool) {
    let app = TestApp::start(pool).await;
    let (run, token) = app.start_run().await;
    let (other_run, _) = app.start_run().await;
    let progress = json!({ "phase": "x" });

    let missing = app
        .call(
            Method::POST,
            &format!("/api/harness-runs/{run}/progress"),
            None,
            Some(progress.clone()),
        )
        .await;
    let wrong = app
        .call(
            Method::POST,
            &format!("/api/harness-runs/{run}/progress"),
            Some(&"0".repeat(64)),
            Some(progress.clone()),
        )
        .await;
    let other = app
        .call(
            Method::POST,
            &format!("/api/harness-runs/{other_run}/progress"),
            Some(&token),
            Some(progress.clone()),
        )
        .await;
    app.call(
        Method::POST,
        &format!("/api/harness-runs/{run}/ask"),
        Some(&token),
        Some(json!({ "question": "?" })),
    )
    .await;
    let while_waiting = app
        .call(
            Method::POST,
            &format!("/api/harness-runs/{run}/progress"),
            Some(&token),
            Some(progress),
        )
        .await;

    assert_eq!(missing, (StatusCode::NOT_FOUND, json!({ "code": "not_found" })));
    assert_eq!(wrong, (StatusCode::NOT_FOUND, json!({ "code": "not_found" })));
    assert_eq!(other, (StatusCode::NOT_FOUND, json!({ "code": "not_found" })));
    assert_eq!(
        while_waiting,
        (StatusCode::CONFLICT, json!({ "code": "harness_run_state" }))
    );
}

#[sqlx::test(migrations = "../../../migrations")]
async fn the_chat_tools_read_harness_skills_and_drive_the_same_rows(pool: sqlx::PgPool) {
    let app = TestApp::start(pool).await;
    let skills = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| {
        std::fs::create_dir(skills.path().join(name)).unwrap();
        std::fs::write(skills.path().join(name).join("SKILL.md"), text).unwrap();
    };
    write(
        "hello",
        "---\nname: hello\ndescription: Greets.\nmetadata:\n  harness-entry: harness/main.py\n  \
         harness-inputs: \"name (string).\"\n---\n\n# How to run it\n",
    );
    write(
        "notes",
        "---\nname: notes\ndescription: Writes notes.\n---\nA plain skill.\n",
    );
    let catalog = FsSkillCatalog::new(skills.path().to_path_buf());
    let sandbox = FakeSandbox::printing("");
    let runtime = SandboxHarnessRuntime::new(
        app.db.clone(),
        sandbox.clone(),
        catalog.clone(),
        "http://api.test/",
    );
    let spec = HarnessSpec {
        name: "hello".into(),
        description: "Greets.".into(),
        inputs: "name (string).".into(),
        entry: HarnessEntry::parse("hello/harness/main.py").unwrap(),
        guide: "# How to run it".into(),
    };
    let key = HarnessRunKey {
        conversation: app.conversation,
        run: HarnessRunId::new(),
    };
    let start = |key: HarnessRunKey, inputs: &str| HarnessStart {
        key,
        spec: spec.clone(),
        inputs: inputs.into(),
        user: app.alice.user_id().unwrap(),
        project: Some(app.project),
    };

    assert_eq!(runtime.list_harnesses().await, vec![spec.clone()]);
    assert!(runtime.start(start(key, "[1]")).await.is_err());
    assert!(sandbox.take_runs().is_empty());
    runtime.start(start(key, r#"{"name": "Ada"}"#)).await.unwrap();

    let runs = sandbox.take_runs();
    assert_eq!(runs.len(), 1);
    let (project, command) = &runs[0];
    assert_eq!(*project, app.project);
    assert!(command.contains(&format!("HARNESS_RUN_ID='\\''{}'\\''", key.run)));
    assert!(command.contains("HARNESS_API_URL='\\''http://api.test'\\''"));
    assert!(command.contains("/opt/skills/hello/harness/main.py"));
    assert!(command.contains("os.setsid()"));
    assert_eq!(
        runtime.find_status(key).await.unwrap().unwrap().state,
        HarnessState::Running
    );
    assert!(!runtime.send_answer(key, "too early").await.unwrap());
    let elsewhere = HarnessRunKey {
        conversation: ConversationId::new(),
        ..key
    };
    assert_eq!(runtime.find_status(elsewhere).await.unwrap(), None);
    assert_eq!(runtime.find_result(key).await.unwrap(), None);

    let broken = SandboxHarnessRuntime::new(
        app.db.clone(),
        FakeSandbox::exiting(127, "python3: not found"),
        catalog,
        "http://api.test",
    );
    let failed_key = HarnessRunKey {
        run: HarnessRunId::new(),
        ..key
    };
    assert!(broken.start(start(failed_key, "{}")).await.is_err());
    let failed = runtime.find_status(failed_key).await.unwrap().unwrap();
    assert_eq!(failed.state, HarnessState::Failed);
    assert!(failed.error.unwrap().contains("python3: not found"));
}

#[tokio::test]
async fn the_skill_catalog_reads_each_folder_and_leaves_out_broken_skills() {
    let skills = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| {
        std::fs::create_dir(skills.path().join(name)).unwrap();
        std::fs::write(skills.path().join(name).join("SKILL.md"), text).unwrap();
    };
    write(
        "hello",
        "---\nname: hello\ndescription: Greets.\nmetadata:\n  harness-entry: harness/main.py\n---\n\n# How to run it\n",
    );
    write(
        "notes",
        "---\nname: notes\ndescription: Writes notes.\n---\nA plain skill.\n",
    );
    write(
        "escape",
        "---\nname: escape\ndescription: Breaks out.\nmetadata:\n  harness-entry: ../x.py\n---\n",
    );
    write("no-frontmatter", "Just text.\n");
    std::fs::create_dir(skills.path().join("empty")).unwrap();

    let listed = FsSkillCatalog::new(skills.path().to_path_buf())
        .list_skills()
        .await;

    let names: Vec<&str> = listed.iter().map(|skill| skill.name()).collect();
    assert_eq!(names, ["hello", "notes"]);
    assert_eq!(
        listed[0].harness().map(|harness| harness.entry.as_str()),
        Some("hello/harness/main.py")
    );
    assert_eq!(listed[0].body(), "# How to run it");
    assert_eq!(listed[1].harness(), None);
    assert_eq!(listed[1].body(), "A plain skill.");
}
