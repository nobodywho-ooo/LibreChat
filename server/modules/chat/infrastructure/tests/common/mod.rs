#![allow(dead_code)]

use chat_application::{
    ConversationService, CreateProject, Delta, DeltaStream, FeedbackService, LanguageModel,
    LanguageModelError, ProjectService, PromptMessage, StartTurn, StartedTurn, TurnService,
};
use chat_domain::{
    ConversationId, MessageId, MessageText, ProjectDescription, ProjectId, ProjectInstructions, ProjectName,
};
use chat_infrastructure::{
    PgConversationRepository, PgMessageFeedbackRepository, PgMessageRepository, PgProjectRepository,
};
use futures::StreamExt;
use futures::stream;
use shared_application::Db;
use shared_domain::{Actor, Role, UserId};
use uuid::Uuid;

pub type Turns = TurnService<PgConversationRepository, PgMessageRepository, FakeModel>;

pub type Conversations =
    ConversationService<PgConversationRepository, PgMessageRepository, PgMessageFeedbackRepository>;
pub type Feedbacks =
    FeedbackService<PgConversationRepository, PgMessageRepository, PgMessageFeedbackRepository>;

pub fn build_conversation_service() -> Conversations {
    ConversationService::new(
        PgConversationRepository,
        PgMessageRepository,
        PgMessageFeedbackRepository,
    )
}

pub fn build_feedback_service() -> Feedbacks {
    FeedbackService::new(
        PgConversationRepository,
        PgMessageRepository,
        PgMessageFeedbackRepository,
    )
}

pub type Projects = ProjectService<PgProjectRepository, PgConversationRepository>;

pub fn build_project_service() -> Projects {
    ProjectService::new(PgProjectRepository, PgConversationRepository)
}

pub fn describe_project(name: &str) -> CreateProject {
    CreateProject {
        name: ProjectName::parse(name).unwrap(),
        description: ProjectDescription::default(),
        instructions: ProjectInstructions::default(),
    }
}

pub async fn create_project(db: &Db, actor: Actor, name: &str) -> ProjectId {
    let mut tx = db.write(actor).await.unwrap();
    let id = build_project_service()
        .create(&mut tx, describe_project(name))
        .await
        .unwrap();
    tx.commit(id).await.unwrap().into_inner()
}

// Stand-ins for member management and conversation assignment until they have use cases.
pub async fn add_project_member(db: &Db, project: ProjectId, member: Actor, role: &str) {
    let mut tx = db.write(Actor::System).await.unwrap();
    sqlx::query("INSERT INTO project_members (project_id, user_id, role) VALUES ($1, $2, $3::project_role)")
        .bind(project.0)
        .bind(member.user_id().unwrap().0)
        .bind(role)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit(()).await.unwrap().into_inner();
}

pub async fn link_conversation(db: &Db, project: ProjectId, conversation: ConversationId) {
    let mut tx = db.write(Actor::System).await.unwrap();
    sqlx::query("INSERT INTO project_conversations (conversation_id, project_id) VALUES ($1, $2)")
        .bind(conversation.0)
        .bind(project.0)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit(()).await.unwrap().into_inner();
}

pub fn build_turn_service(model: FakeModel) -> Turns {
    TurnService::new(PgConversationRepository, PgMessageRepository, model)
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
    }
}

pub async fn start(db: &Db, turns: &Turns, actor: Actor, input: StartTurn) -> StartedTurn {
    let mut tx = db.write(actor).await.unwrap();
    let turn = turns.start(&mut tx, input).await.unwrap();
    tx.commit(turn).await.unwrap().into_inner()
}

#[derive(Clone)]
pub enum Reply {
    Deltas(Vec<Delta>),
    DeltasThenHang(Vec<Delta>),
    Unavailable,
}

#[derive(Clone)]
pub struct FakeModel {
    reply: Reply,
    title: Option<String>,
}

impl FakeModel {
    pub fn replying(deltas: Vec<Delta>) -> Self {
        Self {
            reply: Reply::Deltas(deltas),
            title: Some("\"A fine title\"".into()),
        }
    }

    pub fn hanging_after(deltas: Vec<Delta>) -> Self {
        Self {
            reply: Reply::DeltasThenHang(deltas),
            ..Self::replying(Vec::new())
        }
    }

    pub fn failing() -> Self {
        Self {
            reply: Reply::Unavailable,
            title: None,
        }
    }
}

impl LanguageModel for FakeModel {
    async fn stream(&self, _prompt: Vec<PromptMessage>) -> Result<DeltaStream, LanguageModelError> {
        match self.reply.clone() {
            Reply::Deltas(deltas) => Ok(stream::iter(deltas.into_iter().map(Ok)).boxed()),
            Reply::DeltasThenHang(deltas) => Ok(stream::iter(deltas.into_iter().map(Ok))
                .chain(stream::pending())
                .boxed()),
            Reply::Unavailable => Err(LanguageModelError("down".into())),
        }
    }

    async fn complete(&self, _prompt: Vec<PromptMessage>) -> Result<String, LanguageModelError> {
        self.title
            .clone()
            .ok_or_else(|| LanguageModelError("down".into()))
    }
}
