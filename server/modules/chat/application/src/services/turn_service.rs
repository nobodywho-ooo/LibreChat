use std::future::Future;

use chat_domain::{
    Conversation, ConversationId, ConversationPolicy, Message, MessageId, MessageText, PartIndex, Reply,
    Thread, Title, UnknownParent,
};
use futures::StreamExt;
use shared_application::{DbError, Tx};
use shared_domain::UserId;

use crate::{
    ConversationRepository, ConversationView, Delta, LanguageModel, MessageRepository, ModelEvent,
    PromptMessage,
};

const MODEL_FAILED: &str = "The model could not finish this reply.";

const TITLE_INSTRUCTION: &str = "Write a title of at most six words for a conversation that \
     starts with the user's message below. Answer with the title only, without quotes.";

#[derive(Clone)]
pub struct TurnService<C, M, L>
where
    C: ConversationRepository,
    M: MessageRepository,
    L: LanguageModel,
{
    conversations: C,
    messages: M,
    model: L,
}

#[derive(Debug, Clone)]
pub struct StartTurn {
    pub conversation_id: Option<ConversationId>,
    pub message_id: MessageId,
    pub parent_id: Option<MessageId>,
    pub text: MessageText,
}

#[derive(Debug, Clone)]
pub struct StartedTurn {
    pub conversation_id: ConversationId,
    pub is_new_conversation: bool,
    pub participants: Vec<UserId>,
    pub user_message: Message,
    pub reply_id: MessageId,
    prompt: Vec<PromptMessage>,
    needs_title: bool,
}

impl StartedTurn {
    fn build_title_prompt(&self) -> Vec<PromptMessage> {
        vec![
            PromptMessage::System(TITLE_INSTRUCTION.to_owned()),
            PromptMessage::User(self.user_message.extract_text()),
        ]
    }
}

#[derive(Debug)]
pub struct GeneratedTurn {
    reply: Message,
    title: Option<Title>,
}

#[derive(Debug)]
pub struct CompletedTurn {
    pub reply: Message,
    pub new_title: Option<Title>,
    pub conversation: ConversationView,
}

#[derive(Debug, thiserror::Error)]
pub enum StartTurnError {
    #[error("forbidden")]
    Forbidden,
    #[error("conversation not found")]
    NotFound,
    #[error("parent message not found")]
    ParentNotFound,
    #[error("message already exists")]
    AlreadyStarted,
    #[error(transparent)]
    Database(#[from] DbError),
}

#[derive(Debug, thiserror::Error)]
pub enum CompleteTurnError {
    #[error("conversation was deleted")]
    ConversationDeleted,
    #[error(transparent)]
    Database(#[from] DbError),
}

impl<C, M, L> TurnService<C, M, L>
where
    C: ConversationRepository,
    M: MessageRepository,
    L: LanguageModel,
{
    pub fn new(conversations: C, messages: M, model: L) -> Self {
        Self {
            conversations,
            messages,
            model,
        }
    }

    pub async fn start(&self, tx: &mut Tx, input: StartTurn) -> Result<StartedTurn, StartTurnError> {
        let Some(user) = tx.actor().user_id() else {
            return Err(StartTurnError::Forbidden);
        };
        let (conversation, mut thread) = match input.conversation_id {
            Some(id) => {
                let conversation = self
                    .conversations
                    .find_for_update(tx, id)
                    .await?
                    .filter(|c| ConversationPolicy::can_post(tx.actor(), c))
                    .ok_or(StartTurnError::NotFound)?;
                let thread = self.messages.load_thread(tx, id).await?;
                (conversation, thread)
            }
            None => {
                if !ConversationPolicy::can_start_conversation(tx.actor()) {
                    return Err(StartTurnError::Forbidden);
                }
                let conversation = Conversation::start(user);
                self.conversations.insert(tx, &conversation).await?;
                (conversation, Thread::default())
            }
        };

        let user_message = Message::from_user(
            input.message_id,
            conversation.id(),
            input.parent_id,
            user,
            input.text,
        );
        if let Err(UnknownParent) = thread.append(user_message.clone()) {
            return Err(StartTurnError::ParentNotFound);
        }
        if !self.messages.insert_if_absent(tx, &user_message).await? {
            return Err(StartTurnError::AlreadyStarted);
        }
        self.conversations
            .update_last_message_at(tx, conversation.id())
            .await?;

        let prompt = thread
            .collect_branch_to(user_message.id())
            .into_iter()
            .map(PromptMessage::from_message)
            .collect();

        Ok(StartedTurn {
            conversation_id: conversation.id(),
            is_new_conversation: input.conversation_id.is_none(),
            participants: conversation.participants().collect(),
            user_message,
            reply_id: MessageId::new(),
            prompt,
            needs_title: conversation.needs_title(),
        })
    }

    pub async fn generate(
        &self,
        turn: &StartedTurn,
        mut on_delta: impl FnMut(PartIndex, &Delta) + Send,
        cancelled: impl Future<Output = ()> + Send,
    ) -> GeneratedTurn {
        let reply = async {
            let mut reply = Reply::start(turn.reply_id, turn.conversation_id, turn.user_message.id());
            let mut events = match self.model.stream(turn.prompt.clone(), &[]).await {
                Ok(events) => events,
                Err(err) => {
                    tracing::warn!(error = %err, "reply generation failed to start");
                    return reply.fail(MODEL_FAILED);
                }
            };
            tokio::pin!(cancelled);
            loop {
                tokio::select! {
                    () = &mut cancelled => return reply.abort(),
                    next = events.next() => match next {
                        Some(Ok(ModelEvent::Delta(delta))) => {
                            let index = match &delta {
                                Delta::Text(chunk) => reply.push_text(chunk),
                                Delta::Think(chunk) => reply.push_think(chunk),
                            };
                            on_delta(index, &delta);
                        }
                        Some(Ok(ModelEvent::ToolCall(call))) => {
                            tracing::warn!(call = ?call, "model called a tool it was not offered");
                        }
                        Some(Err(err)) => {
                            tracing::warn!(error = %err, "reply generation failed");
                            return reply.fail(MODEL_FAILED);
                        }
                        None => return reply.finish(),
                    },
                }
            }
        };
        let title = async {
            if !turn.needs_title {
                return None;
            }
            match self.model.complete(turn.build_title_prompt()).await {
                Ok(raw) => Title::parse_generated(&raw).ok(),
                Err(err) => {
                    tracing::warn!(error = %err, "title generation failed");
                    None
                }
            }
        };
        let (reply, title) = tokio::join!(reply, title);
        GeneratedTurn { reply, title }
    }

    pub async fn complete(
        &self,
        tx: &mut Tx,
        generated: GeneratedTurn,
    ) -> Result<CompletedTurn, CompleteTurnError> {
        let id = generated.reply.conversation_id();
        if self.conversations.find_for_update(tx, id).await?.is_none() {
            return Err(CompleteTurnError::ConversationDeleted);
        }
        self.messages.insert_if_absent(tx, &generated.reply).await?;
        let new_title = match generated.title {
            Some(title) if self.conversations.set_title_if_missing(tx, id, &title).await? => Some(title),
            _ => None,
        };
        let conversation = self
            .conversations
            .find_view(tx, id)
            .await?
            .ok_or(CompleteTurnError::ConversationDeleted)?;
        Ok(CompletedTurn {
            reply: generated.reply,
            new_title,
            conversation,
        })
    }
}
