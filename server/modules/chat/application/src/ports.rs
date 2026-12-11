use std::future::Future;

use chat_domain::{
    Author, Conversation, ConversationId, Feedback, Message, MessageId, Project, ProjectId, Thread, Title,
    ToolCall, WebSource,
};
use futures::stream::BoxStream;
use shared_application::{DbError, Tx};
use shared_domain::UserId;

use crate::{
    ConversationCursor, ConversationView, MessageView, ProjectCursor, ProjectSummaryView, ProjectView,
};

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

    fn find_view(
        &self,
        tx: &mut Tx,
        id: ConversationId,
    ) -> impl Future<Output = Result<Option<ConversationView>, DbError>> + Send;

    fn list_by_participant(
        &self,
        tx: &mut Tx,
        participant: UserId,
        after: Option<ConversationCursor>,
        limit: u32,
    ) -> impl Future<Output = Result<Vec<ConversationView>, DbError>> + Send;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsertProjectOutcome {
    Inserted,
    NameTaken,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateProjectOutcome {
    Updated { version: i64 },
    NameTaken,
    Stale,
}

pub trait ProjectRepository: Send + Sync {
    fn find(
        &self,
        tx: &mut Tx,
        id: ProjectId,
    ) -> impl Future<Output = Result<Option<Project>, DbError>> + Send;

    fn find_for_update(
        &self,
        tx: &mut Tx,
        id: ProjectId,
    ) -> impl Future<Output = Result<Option<Project>, DbError>> + Send;

    fn insert(
        &self,
        tx: &mut Tx,
        project: &Project,
    ) -> impl Future<Output = Result<InsertProjectOutcome, DbError>> + Send;

    fn update_details(
        &self,
        tx: &mut Tx,
        project: &Project,
    ) -> impl Future<Output = Result<UpdateProjectOutcome, DbError>> + Send;

    fn delete(&self, tx: &mut Tx, id: ProjectId) -> impl Future<Output = Result<(), DbError>> + Send;

    fn find_view(
        &self,
        tx: &mut Tx,
        id: ProjectId,
    ) -> impl Future<Output = Result<Option<ProjectView>, DbError>> + Send;

    fn list_by_member(
        &self,
        tx: &mut Tx,
        member: UserId,
        after: Option<ProjectCursor>,
        limit: u32,
    ) -> impl Future<Output = Result<Vec<ProjectSummaryView>, DbError>> + Send;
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolDefinition {
    pub name: &'static str,
    pub description: &'static str,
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
}

#[derive(Debug, thiserror::Error)]
#[error("web search: {0}")]
pub struct WebSearchError(pub String);

pub trait WebSearch: Send + Sync {
    fn search(&self, query: &str) -> impl Future<Output = Result<Vec<WebSource>, WebSearchError>> + Send;
}

pub trait TurnPorts: Clone + Send + Sync + 'static {
    type Conversations: ConversationRepository + Clone;
    type Messages: MessageRepository + Clone;
    type Model: LanguageModel + Clone;
    type Search: WebSearch + Clone;
}
