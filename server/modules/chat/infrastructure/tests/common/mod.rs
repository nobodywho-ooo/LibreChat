#![allow(dead_code)]

pub mod fake_vllm;

use chat_application::{
    ConversationService, Delta, FeedbackService, LanguageModel, LanguageModelError, ModelEvent,
    ModelEventStream, PromptMessage, StartTurn, StartedTurn, Tool, TurnService,
};
use chat_domain::{MessageId, MessageText};
use chat_infrastructure::{PgConversationRepository, PgMessageFeedbackRepository, PgMessageRepository};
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

pub fn build_turn_service(model: FakeModel) -> Turns {
    TurnService::new(PgConversationRepository, PgMessageRepository, model)
}

pub async fn create_user(db: &Db) -> Actor {
    let id = UserId::new();
    let mut tx = db.write(Actor::System).await.unwrap();
    sqlx::query("INSERT INTO users (id, identity_id, role) VALUES ($1, $2, 'USER')")
        .bind(id.0)
        .bind(Uuid::now_v7())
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
    async fn stream(
        &self,
        _prompt: Vec<PromptMessage>,
        _tools: &[Tool],
    ) -> Result<ModelEventStream, LanguageModelError> {
        let into_events =
            |deltas: Vec<Delta>| stream::iter(deltas.into_iter().map(|d| Ok(ModelEvent::Delta(d))));
        match self.reply.clone() {
            Reply::Deltas(deltas) => Ok(into_events(deltas).boxed()),
            Reply::DeltasThenHang(deltas) => Ok(into_events(deltas).chain(stream::pending()).boxed()),
            Reply::Unavailable => Err(LanguageModelError("down".into())),
        }
    }

    async fn complete(&self, _prompt: Vec<PromptMessage>) -> Result<String, LanguageModelError> {
        self.title
            .clone()
            .ok_or_else(|| LanguageModelError("down".into()))
    }
}
