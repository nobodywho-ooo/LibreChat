use std::borrow::Cow;
use std::future::Future;

use chat_domain::{
    Author, CodeRun, Conversation, ConversationId, DriveListing, DriveUnavailable, Feedback, HarnessCall,
    HarnessMessage, HarnessResult, HarnessRun, HarnessRunId, HarnessSpec, HarnessStatus, Message, MessageId,
    ProjectAccess, Skill, Thread, Title, ToolCall, WebSource,
};
use chrono::{DateTime, Utc};
use futures::stream::BoxStream;
use shared_application::{DbError, PageCursor, Tx};
use shared_domain::{AuditEvent, ProjectId, UserId};

use crate::{ConversationView, HarnessRunView, LatestHarnessRun, MessageView, ProjectBrief, ProjectFilter};

pub trait ConversationRepository: Send + Sync {
    fn find(
        &self,
        tx: &mut Tx,
        id: ConversationId,
    ) -> impl Future<Output = Result<Option<Conversation>, DbError>> + Send;

    fn find_for_update(
        &self,
        tx: &mut Tx,
        id: ConversationId,
    ) -> impl Future<Output = Result<Option<Conversation>, DbError>> + Send;

    fn insert(
        &self,
        tx: &mut Tx,
        conversation: &Conversation,
    ) -> impl Future<Output = Result<(), DbError>> + Send;

    fn save_title(
        &self,
        tx: &mut Tx,
        conversation: &Conversation,
    ) -> impl Future<Output = Result<(), DbError>> + Send;

    fn set_title_if_missing(
        &self,
        tx: &mut Tx,
        id: ConversationId,
        title: &Title,
    ) -> impl Future<Output = Result<bool, DbError>> + Send;

    fn update_last_message_at(
        &self,
        tx: &mut Tx,
        id: ConversationId,
    ) -> impl Future<Output = Result<(), DbError>> + Send;

    fn delete(&self, tx: &mut Tx, id: ConversationId) -> impl Future<Output = Result<(), DbError>> + Send;

    fn delete_by_project(
        &self,
        tx: &mut Tx,
        project_id: ProjectId,
    ) -> impl Future<Output = Result<Vec<ConversationId>, DbError>> + Send;

    fn archive_by_project(
        &self,
        tx: &mut Tx,
        project_id: ProjectId,
    ) -> impl Future<Output = Result<(), DbError>> + Send;

    fn unlink_project(
        &self,
        tx: &mut Tx,
        project_id: ProjectId,
    ) -> impl Future<Output = Result<(), DbError>> + Send;

    fn find_project(
        &self,
        tx: &mut Tx,
        id: ConversationId,
    ) -> impl Future<Output = Result<Option<ProjectId>, DbError>> + Send;

    fn find_project_brief(
        &self,
        tx: &mut Tx,
        project: ProjectId,
    ) -> impl Future<Output = Result<Option<ProjectBrief>, DbError>> + Send;

    fn set_project(
        &self,
        tx: &mut Tx,
        id: ConversationId,
        project: Option<ProjectId>,
    ) -> impl Future<Output = Result<(), DbError>> + Send;

    fn find_project_access(
        &self,
        tx: &mut Tx,
        project: ProjectId,
        user: UserId,
    ) -> impl Future<Output = Result<ProjectAccess, DbError>> + Send;

    fn find_access_through_project(
        &self,
        tx: &mut Tx,
        conversation: ConversationId,
        user: UserId,
    ) -> impl Future<Output = Result<ProjectAccess, DbError>> + Send;

    fn insert_participant(
        &self,
        tx: &mut Tx,
        conversation: ConversationId,
        user: UserId,
    ) -> impl Future<Output = Result<(), DbError>> + Send;

    fn find_view(
        &self,
        tx: &mut Tx,
        id: ConversationId,
    ) -> impl Future<Output = Result<Option<ConversationView>, DbError>> + Send;

    fn list_visible_to(
        &self,
        tx: &mut Tx,
        viewer: UserId,
        filter: ProjectFilter,
        after: Option<PageCursor>,
        limit: u32,
    ) -> impl Future<Output = Result<Vec<ConversationView>, DbError>> + Send;
}

pub trait MessageRepository: Send + Sync {
    fn find(
        &self,
        tx: &mut Tx,
        id: MessageId,
    ) -> impl Future<Output = Result<Option<Message>, DbError>> + Send;

    fn insert_if_absent(
        &self,
        tx: &mut Tx,
        message: &Message,
    ) -> impl Future<Output = Result<bool, DbError>> + Send;

    fn load_thread(
        &self,
        tx: &mut Tx,
        id: ConversationId,
    ) -> impl Future<Output = Result<Thread, DbError>> + Send;

    fn list_by_conversation(
        &self,
        tx: &mut Tx,
        id: ConversationId,
    ) -> impl Future<Output = Result<Vec<MessageView>, DbError>> + Send;
}

pub trait MessageFeedbackRepository: Send + Sync {
    fn upsert(
        &self,
        tx: &mut Tx,
        message_id: MessageId,
        user: UserId,
        feedback: &Feedback,
    ) -> impl Future<Output = Result<(), DbError>> + Send;

    fn delete(
        &self,
        tx: &mut Tx,
        message_id: MessageId,
        user: UserId,
    ) -> impl Future<Output = Result<(), DbError>> + Send;

    fn list_by_conversation_and_user(
        &self,
        tx: &mut Tx,
        conversation_id: ConversationId,
        user: UserId,
    ) -> impl Future<Output = Result<Vec<(MessageId, Feedback)>, DbError>> + Send;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromptMessage {
    System(String),
    User(String),
    Assistant { text: String, tool_calls: Vec<ToolCall> },
    ToolResult { call_id: String, content: String },
}

impl PromptMessage {
    pub fn from_message(message: &Message) -> Self {
        let text = message.extract_text();
        match message.author() {
            Author::User(_) => Self::User(text),
            Author::Model => Self::Assistant {
                text,
                tool_calls: Vec::new(),
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolDefinition {
    pub name: &'static str,
    pub description: Cow<'static, str>,
    pub parameters: &'static [ToolParameter],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolParameter {
    pub name: &'static str,
    pub description: &'static str,
    pub required: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Delta {
    Text(String),
    Think(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelEvent {
    Delta(Delta),
    ToolCall(ToolCall),
}

#[derive(Debug, thiserror::Error)]
#[error("language model: {0}")]
pub struct LanguageModelError(pub String);

pub type ModelEventStream = BoxStream<'static, Result<ModelEvent, LanguageModelError>>;

pub trait LanguageModel: Send + Sync {
    fn stream(
        &self,
        prompt: Vec<PromptMessage>,
        tools: &[ToolDefinition],
    ) -> impl Future<Output = Result<ModelEventStream, LanguageModelError>> + Send;

    fn complete(
        &self,
        prompt: Vec<PromptMessage>,
    ) -> impl Future<Output = Result<String, LanguageModelError>> + Send;

    fn generate(
        &self,
        prompt: Vec<PromptMessage>,
        schema: Option<&str>,
    ) -> impl Future<Output = Result<String, LanguageModelError>> + Send;
}

#[derive(Debug, thiserror::Error)]
#[error("web search: {0}")]
pub struct WebSearchError(pub String);

pub trait WebSearch: Send + Sync {
    fn search(&self, query: &str) -> impl Future<Output = Result<Vec<WebSource>, WebSearchError>> + Send;
}

#[derive(Debug, thiserror::Error)]
#[error("code sandbox: {0}")]
pub struct CodeSandboxError(pub String);

pub trait CodeSandbox: Send + Sync {
    fn run_bash(
        &self,
        project: ProjectId,
        command: &str,
    ) -> impl Future<Output = Result<CodeRun, CodeSandboxError>> + Send;
}

#[derive(Debug, thiserror::Error)]
pub enum OneDriveError {
    #[error("onedrive unavailable: {0:?}")]
    Unavailable(DriveUnavailable),
    #[error("onedrive: {0}")]
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriveDownload {
    pub name: String,
    pub url: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HarnessRunKey {
    pub conversation: ConversationId,
    pub run: HarnessRunId,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HarnessStart {
    pub key: HarnessRunKey,
    pub spec: HarnessSpec,
    pub inputs: String,
    pub user: UserId,
    pub project: Option<ProjectId>,
}

#[derive(Debug, thiserror::Error)]
pub enum HarnessError {
    #[error("invalid harness inputs: {0}")]
    InvalidInputs(String),
    #[error("harness runtime: {0}")]
    Failed(String),
}

#[derive(Clone, PartialEq, Eq)]
pub struct HarnessRunToken(pub String);

impl std::fmt::Debug for HarnessRunToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HarnessRunToken(..)")
    }
}

pub trait HarnessRunRepository: Send + Sync {
    fn insert(
        &self,
        tx: &mut Tx,
        run: &HarnessRun,
    ) -> impl Future<Output = Result<HarnessRunToken, DbError>> + Send;

    fn check_token(
        &self,
        tx: &mut Tx,
        id: HarnessRunId,
        token: &str,
    ) -> impl Future<Output = Result<bool, DbError>> + Send;

    fn find(
        &self,
        tx: &mut Tx,
        id: HarnessRunId,
    ) -> impl Future<Output = Result<Option<HarnessRun>, DbError>> + Send;

    fn find_for_update(
        &self,
        tx: &mut Tx,
        id: HarnessRunId,
    ) -> impl Future<Output = Result<Option<HarnessRun>, DbError>> + Send;

    fn update(&self, tx: &mut Tx, run: &HarnessRun) -> impl Future<Output = Result<(), DbError>> + Send;

    fn list_active(
        &self,
        tx: &mut Tx,
        started_before: DateTime<Utc>,
    ) -> impl Future<Output = Result<Vec<HarnessRun>, DbError>> + Send;

    fn insert_message(
        &self,
        tx: &mut Tx,
        run: HarnessRunId,
        message: &HarnessMessage,
    ) -> impl Future<Output = Result<(), DbError>> + Send;

    fn update_last_step_detail(
        &self,
        tx: &mut Tx,
        run: HarnessRunId,
        detail: &str,
    ) -> impl Future<Output = Result<(), DbError>> + Send;

    fn list_latest_by_project(
        &self,
        tx: &mut Tx,
        project: ProjectId,
    ) -> impl Future<Output = Result<Vec<LatestHarnessRun>, DbError>> + Send;

    fn list_views_by_conversation(
        &self,
        tx: &mut Tx,
        conversation: ConversationId,
    ) -> impl Future<Output = Result<Vec<HarnessRunView>, DbError>> + Send;

    fn insert_call(
        &self,
        tx: &mut Tx,
        call: &HarnessCall,
        started_at: DateTime<Utc>,
        finished_at: DateTime<Utc>,
    ) -> impl Future<Output = Result<(), DbError>> + Send;
}

pub trait SkillCatalog: Send + Sync {
    fn list_skills(&self) -> impl Future<Output = Vec<Skill>> + Send;
}

pub trait HarnessRuntime: Send + Sync {
    fn list_harnesses(&self) -> impl Future<Output = Vec<HarnessSpec>> + Send;

    fn start(&self, start: HarnessStart) -> impl Future<Output = Result<(), HarnessError>> + Send;

    fn find_status(
        &self,
        key: HarnessRunKey,
    ) -> impl Future<Output = Result<Option<HarnessStatus>, HarnessError>> + Send;

    fn send_answer(
        &self,
        key: HarnessRunKey,
        text: &str,
    ) -> impl Future<Output = Result<bool, HarnessError>> + Send;

    fn find_result(
        &self,
        key: HarnessRunKey,
    ) -> impl Future<Output = Result<Option<HarnessResult>, HarnessError>> + Send;

    fn cancel(&self, key: HarnessRunKey) -> impl Future<Output = Result<bool, HarnessError>> + Send;
}

pub trait OneDrive: Send + Sync {
    fn check_connected(&self, user: UserId) -> impl Future<Output = Result<bool, OneDriveError>> + Send;

    fn search(
        &self,
        user: UserId,
        query: &str,
    ) -> impl Future<Output = Result<DriveListing, OneDriveError>> + Send;

    fn list(
        &self,
        user: UserId,
        folder: Option<&str>,
    ) -> impl Future<Output = Result<DriveListing, OneDriveError>> + Send;

    fn find_download(
        &self,
        user: UserId,
        file: &str,
    ) -> impl Future<Output = Result<DriveDownload, OneDriveError>> + Send;
}

pub trait ChatJobs: Send + Sync {
    fn enqueue_audit_entry(
        &self,
        tx: &mut Tx,
        event: AuditEvent,
    ) -> impl Future<Output = Result<(), DbError>> + Send;
}

pub trait TurnPorts: Clone + Send + Sync + 'static {
    type Conversations: ConversationRepository + Clone;
    type Messages: MessageRepository + Clone;
    type Model: LanguageModel + Clone;
    type Search: WebSearch + Clone;
    type Sandbox: CodeSandbox + Clone;
    type Drive: OneDrive + Clone;
    type Harness: HarnessRuntime + Clone;
    type HarnessRuns: HarnessRunRepository + Clone + Default;
    type Jobs: ChatJobs + Clone;
}

pub trait ConversationPorts: Clone + Send + Sync + 'static {
    type Conversations: ConversationRepository + Clone;
    type Messages: MessageRepository + Clone;
    type Feedback: MessageFeedbackRepository + Clone;
    type Jobs: ChatJobs + Clone;
}
