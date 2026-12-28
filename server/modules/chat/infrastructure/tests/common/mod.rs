#![allow(dead_code)]

pub mod fake_vllm;

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use chat_application::{
    CodeSandbox, CodeSandboxError, Delta, DriveDownload, FeedbackService, HarnessError, HarnessRunKey,
    HarnessRuntime, HarnessStart, LanguageModel, LanguageModelError, ModelEvent, ModelEventStream, OneDrive,
    OneDriveError, PromptMessage, StartTurn, StartedTurn, ToolDefinition, Toolbox, TurnPorts, TurnService,
    WebSearch, WebSearchError,
};
use chat_domain::{
    CodeRun, ConversationId, DriveListing, DriveUnavailable, HarnessResult, HarnessSpec, HarnessStatus,
    MessageId, MessageText, WebSource,
};
use chat_infrastructure::{
    Chat, Conversations, PgChatJobs, PgConversationRepository, PgHarnessRunRepository,
    PgMessageFeedbackRepository, PgMessageRepository,
};
use futures::StreamExt;
use futures::stream;
use shared_application::Db;
use shared_domain::{Actor, ProjectId, Role, UserId};
use uuid::Uuid;

#[derive(Clone)]
pub struct TestTurnPorts;

impl TurnPorts for TestTurnPorts {
    type Conversations = PgConversationRepository;
    type Messages = PgMessageRepository;
    type Model = FakeModel;
    type Search = FakeWebSearch;
    type Sandbox = FakeSandbox;
    type Drive = FakeOneDrive;
    type Harness = FakeHarnessRuntime;
    type HarnessRuns = PgHarnessRunRepository;
    type Jobs = PgChatJobs;
}

pub type Turns = TurnService<TestTurnPorts>;

pub type Feedbacks =
    FeedbackService<PgConversationRepository, PgMessageRepository, PgMessageFeedbackRepository>;

pub fn build_conversation_service() -> Conversations {
    Chat::build_conversation_service()
}

pub fn build_feedback_service() -> Feedbacks {
    FeedbackService::new(
        PgConversationRepository,
        PgMessageRepository,
        PgMessageFeedbackRepository,
    )
}

pub async fn link_conversation(db: &Db, project: ProjectId, conversation: ConversationId) {
    let mut tx = db.write(Actor::System).await.unwrap();
    sqlx::query(
        "INSERT INTO project_conversations (conversation_id, project_id) VALUES ($1, $2)
         ON CONFLICT (conversation_id) DO UPDATE SET project_id = EXCLUDED.project_id",
    )
    .bind(conversation.0)
    .bind(project.0)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit(()).await.unwrap().into_inner();
}

pub async fn unlink_conversation(db: &Db, conversation: ConversationId) {
    let mut tx = db.write(Actor::System).await.unwrap();
    sqlx::query("DELETE FROM project_conversations WHERE conversation_id = $1")
        .bind(conversation.0)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit(()).await.unwrap().into_inner();
}

pub async fn list_audit_events(db: &Db) -> Vec<serde_json::Value> {
    let mut tx = db.read(Actor::System).await.unwrap();
    let events: Vec<serde_json::Value> = sqlx::query_scalar(
        "SELECT input->'event' FROM underway.task
         WHERE task_queue_name = 'audit_record_entry' ORDER BY id",
    )
    .fetch_all(tx.conn())
    .await
    .unwrap();
    tx.commit(events).await.unwrap().into_inner()
}

pub fn build_turn_service(model: FakeModel) -> Turns {
    Turns::new(
        PgConversationRepository,
        PgMessageRepository,
        model.clone(),
        Toolbox::new(model, None, None, None, None),
        PgChatJobs,
    )
}

pub fn build_turn_service_with_search(model: FakeModel, web_search: FakeWebSearch) -> Turns {
    Turns::new(
        PgConversationRepository,
        PgMessageRepository,
        model.clone(),
        Toolbox::new(model, Some(web_search), None, None, None),
        PgChatJobs,
    )
}

pub async fn create_user(db: &Db) -> Actor {
    create_named_user(db, "User").await
}

pub async fn create_named_user(db: &Db, name: &str) -> Actor {
    let id = UserId::new();
    let mut tx = db.write(Actor::System).await.unwrap();
    sqlx::query("INSERT INTO users (id, identity_id, role, email, name) VALUES ($1, $2, 'USER', $3, $4)")
        .bind(id.0)
        .bind(Uuid::now_v7())
        .bind(format!("{}@example.com", name.to_lowercase()))
        .bind(name)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit(()).await.unwrap().into_inner();
    Actor::User { id, role: Role::User }
}

pub fn build_first_message(text: &str) -> StartTurn {
    StartTurn {
        conversation_id: None,
        message_id: MessageId::new(),
        parent_id: None,
        text: MessageText::parse(text).unwrap(),
        tools: Vec::new(),
        project: None,
    }
}

pub async fn start(db: &Db, turns: &Turns, actor: Actor, mut input: StartTurn) -> StartedTurn {
    if input.conversation_id.is_none() && input.project.is_none() {
        input.project = Some(create_project_with(db, &[(actor, "member")]).await);
    }
    let mut tx = db.write(actor).await.unwrap();
    let turn = turns.start(&mut tx, input).await.unwrap();
    tx.commit(turn).await.unwrap().into_inner()
}

#[derive(Clone)]
enum Reply {
    Repeating(Vec<ModelEvent>),
    Rounds(Arc<Mutex<VecDeque<Vec<ModelEvent>>>>),
    EventsThenHang(Vec<ModelEvent>),
    Unavailable,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ModelRequest {
    pub prompt: Vec<PromptMessage>,
    pub tools: Vec<ToolDefinition>,
}

pub type Generation = (Vec<PromptMessage>, Option<String>);

#[derive(Clone)]
pub struct FakeModel {
    reply: Reply,
    title: Option<String>,
    requests: Arc<Mutex<Vec<ModelRequest>>>,
    generations: Arc<Mutex<Vec<Generation>>>,
}

impl FakeModel {
    pub fn replying(deltas: Vec<Delta>) -> Self {
        Self::build(Reply::Repeating(Self::wrap_deltas(deltas)))
    }

    pub fn answering_rounds(rounds: Vec<Vec<ModelEvent>>) -> Self {
        Self::build(Reply::Rounds(Arc::new(Mutex::new(rounds.into()))))
    }

    pub fn hanging_after(deltas: Vec<Delta>) -> Self {
        Self::build(Reply::EventsThenHang(Self::wrap_deltas(deltas)))
    }

    pub fn failing() -> Self {
        Self {
            title: None,
            ..Self::build(Reply::Unavailable)
        }
    }

    pub fn take_generations(&self) -> Vec<Generation> {
        std::mem::take(&mut self.generations.lock().unwrap())
    }

    pub fn take_requests(&self) -> Vec<ModelRequest> {
        std::mem::take(&mut self.requests.lock().unwrap())
    }

    fn build(reply: Reply) -> Self {
        Self {
            reply,
            title: Some("\"A fine title\"".into()),
            requests: Arc::default(),
            generations: Arc::default(),
        }
    }

    fn wrap_deltas(deltas: Vec<Delta>) -> Vec<ModelEvent> {
        deltas.into_iter().map(ModelEvent::Delta).collect()
    }
}

impl LanguageModel for FakeModel {
    async fn stream(
        &self,
        prompt: Vec<PromptMessage>,
        tools: &[ToolDefinition],
    ) -> Result<ModelEventStream, LanguageModelError> {
        self.requests.lock().unwrap().push(ModelRequest {
            prompt,
            tools: tools.to_vec(),
        });
        let into_stream = |events: Vec<ModelEvent>| stream::iter(events.into_iter().map(Ok));
        match &self.reply {
            Reply::Repeating(events) => Ok(into_stream(events.clone()).boxed()),
            Reply::Rounds(rounds) => {
                let events = rounds.lock().unwrap().pop_front().unwrap_or_default();
                Ok(into_stream(events).boxed())
            }
            Reply::EventsThenHang(events) => Ok(into_stream(events.clone()).chain(stream::pending()).boxed()),
            Reply::Unavailable => Err(LanguageModelError("down".into())),
        }
    }

    async fn complete(&self, _prompt: Vec<PromptMessage>) -> Result<String, LanguageModelError> {
        self.title
            .clone()
            .ok_or_else(|| LanguageModelError("down".into()))
    }

    async fn generate(
        &self,
        prompt: Vec<PromptMessage>,
        schema: Option<&str>,
    ) -> Result<String, LanguageModelError> {
        self.generations
            .lock()
            .unwrap()
            .push((prompt, schema.map(str::to_owned)));
        Ok(r#"{"greeting": "Hello"}"#.to_owned())
    }
}

#[derive(Clone)]
enum SearchResult {
    Found(Vec<WebSource>),
    Failing,
    Hanging,
}

#[derive(Clone)]
pub struct FakeWebSearch {
    result: SearchResult,
    queries: Arc<Mutex<Vec<String>>>,
}

impl FakeWebSearch {
    pub fn finding(sources: Vec<WebSource>) -> Self {
        Self::build(SearchResult::Found(sources))
    }

    pub fn failing() -> Self {
        Self::build(SearchResult::Failing)
    }

    pub fn hanging() -> Self {
        Self::build(SearchResult::Hanging)
    }

    pub fn take_queries(&self) -> Vec<String> {
        std::mem::take(&mut self.queries.lock().unwrap())
    }

    fn build(result: SearchResult) -> Self {
        Self {
            result,
            queries: Arc::default(),
        }
    }
}

impl WebSearch for FakeWebSearch {
    async fn search(&self, query: &str) -> Result<Vec<WebSource>, WebSearchError> {
        self.queries.lock().unwrap().push(query.to_owned());
        match &self.result {
            SearchResult::Found(sources) => Ok(sources.clone()),
            SearchResult::Failing => Err(WebSearchError("down".into())),
            SearchResult::Hanging => std::future::pending().await,
        }
    }
}

pub fn build_turn_service_with_sandbox(model: FakeModel, sandbox: FakeSandbox) -> Turns {
    Turns::new(
        PgConversationRepository,
        PgMessageRepository,
        model.clone(),
        Toolbox::new(model, None, Some(sandbox), None, None),
        PgChatJobs,
    )
}

#[derive(Clone)]
pub struct FakeSandbox {
    run: CodeRun,
    runs: Arc<Mutex<Vec<(ProjectId, String)>>>,
}

impl FakeSandbox {
    pub fn printing(stdout: &str) -> Self {
        Self {
            run: CodeRun {
                stdout: stdout.to_owned(),
                stderr: String::new(),
                exit_code: Some(0),
                timed_out: false,
            },
            runs: Arc::default(),
        }
    }

    pub fn exiting(code: i64, stderr: &str) -> Self {
        Self {
            run: CodeRun {
                stdout: String::new(),
                stderr: stderr.to_owned(),
                exit_code: Some(code),
                timed_out: false,
            },
            runs: Arc::default(),
        }
    }

    pub fn take_runs(&self) -> Vec<(ProjectId, String)> {
        std::mem::take(&mut self.runs.lock().unwrap())
    }
}

impl CodeSandbox for FakeSandbox {
    async fn run_bash(&self, project: ProjectId, command: &str) -> Result<CodeRun, CodeSandboxError> {
        self.runs.lock().unwrap().push((project, command.to_owned()));
        Ok(self.run.clone())
    }
}

pub async fn create_project_with(db: &Db, members: &[(Actor, &str)]) -> ProjectId {
    let project = ProjectId::new();
    let mut tx = db.write(Actor::System).await.unwrap();
    let creator = members[0].0.user_id().unwrap().0;
    sqlx::query("INSERT INTO projects (id, created_by_user_id, name) VALUES ($1, $2, $3)")
        .bind(project.0)
        .bind(creator)
        .bind(project.to_string())
        .execute(tx.conn())
        .await
        .unwrap();
    for (member, role) in members {
        sqlx::query(
            "INSERT INTO project_members (project_id, user_id, role) VALUES ($1, $2, $3::project_role)",
        )
        .bind(project.0)
        .bind(member.user_id().unwrap().0)
        .bind(*role)
        .execute(tx.conn())
        .await
        .unwrap();
    }
    tx.commit(project).await.unwrap().into_inner()
}

pub fn build_turn_service_with_onedrive(
    model: FakeModel,
    sandbox: FakeSandbox,
    onedrive: FakeOneDrive,
) -> Turns {
    Turns::new(
        PgConversationRepository,
        PgMessageRepository,
        model.clone(),
        Toolbox::new(model, None, Some(sandbox), Some(onedrive), None),
        PgChatJobs,
    )
}

#[derive(Clone)]
pub struct FakeOneDrive {
    unavailable: Option<DriveUnavailable>,
    listing: DriveListing,
    download: DriveDownload,
    users: Arc<Mutex<Vec<UserId>>>,
}

impl FakeOneDrive {
    pub fn serving(listing: DriveListing, download: DriveDownload) -> Self {
        Self {
            unavailable: None,
            listing,
            download,
            users: Arc::default(),
        }
    }

    pub fn unavailable(reason: DriveUnavailable) -> Self {
        Self {
            unavailable: Some(reason),
            ..Self::serving(
                DriveListing::default(),
                DriveDownload {
                    name: String::new(),
                    url: String::new(),
                },
            )
        }
    }

    pub fn take_users(&self) -> Vec<UserId> {
        std::mem::take(&mut self.users.lock().unwrap())
    }

    fn record_call(&self, user: UserId) -> Result<(), OneDriveError> {
        self.users.lock().unwrap().push(user);
        match self.unavailable {
            None => Ok(()),
            Some(reason) => Err(OneDriveError::Unavailable(reason)),
        }
    }
}

impl OneDrive for FakeOneDrive {
    async fn check_connected(&self, _user: UserId) -> Result<bool, OneDriveError> {
        Ok(self.unavailable != Some(DriveUnavailable::NotConnected))
    }

    async fn search(&self, user: UserId, _query: &str) -> Result<DriveListing, OneDriveError> {
        self.record_call(user)?;
        Ok(self.listing.clone())
    }

    async fn list(&self, user: UserId, _folder: Option<&str>) -> Result<DriveListing, OneDriveError> {
        self.record_call(user)?;
        Ok(self.listing.clone())
    }

    async fn find_download(&self, user: UserId, _file: &str) -> Result<DriveDownload, OneDriveError> {
        self.record_call(user)?;
        Ok(self.download.clone())
    }
}

pub fn build_turn_service_with_harness(model: FakeModel, harness: FakeHarnessRuntime) -> Turns {
    Turns::new(
        PgConversationRepository,
        PgMessageRepository,
        model.clone(),
        Toolbox::new(model, None, None, None, Some(harness)),
        PgChatJobs,
    )
}

#[derive(Clone, Default)]
pub struct FakeHarnessRuntime {
    harnesses: Vec<HarnessSpec>,
    status: Option<HarnessStatus>,
    result: Option<HarnessResult>,
    starts: Arc<Mutex<Vec<HarnessStart>>>,
    answers: Arc<Mutex<Vec<(HarnessRunKey, String)>>>,
}

impl FakeHarnessRuntime {
    pub fn offering(harnesses: Vec<HarnessSpec>) -> Self {
        Self {
            harnesses,
            ..Self::default()
        }
    }

    pub fn reporting(self, status: HarnessStatus, result: Option<HarnessResult>) -> Self {
        Self {
            status: Some(status),
            result,
            ..self
        }
    }

    pub fn take_starts(&self) -> Vec<HarnessStart> {
        std::mem::take(&mut self.starts.lock().unwrap())
    }

    pub fn take_answers(&self) -> Vec<(HarnessRunKey, String)> {
        std::mem::take(&mut self.answers.lock().unwrap())
    }
}

impl HarnessRuntime for FakeHarnessRuntime {
    async fn list_harnesses(&self) -> Vec<HarnessSpec> {
        self.harnesses.clone()
    }

    async fn start(&self, start: HarnessStart) -> Result<(), HarnessError> {
        if !start.inputs.trim_start().starts_with('{') {
            return Err(HarnessError::InvalidInputs(
                "the inputs must be a JSON object".into(),
            ));
        }
        self.starts.lock().unwrap().push(start);
        Ok(())
    }

    async fn find_status(&self, _key: HarnessRunKey) -> Result<Option<HarnessStatus>, HarnessError> {
        Ok(self.status.clone())
    }

    async fn send_answer(&self, key: HarnessRunKey, text: &str) -> Result<bool, HarnessError> {
        if self.status.is_none() {
            return Ok(false);
        }
        self.answers.lock().unwrap().push((key, text.to_owned()));
        Ok(true)
    }

    async fn find_result(&self, _key: HarnessRunKey) -> Result<Option<HarnessResult>, HarnessError> {
        Ok(self.result.clone())
    }

    async fn cancel(&self, _key: HarnessRunKey) -> Result<bool, HarnessError> {
        Ok(self.status.is_some())
    }
}
