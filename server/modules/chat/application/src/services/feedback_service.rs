use chat_domain::{ConversationId, ConversationPolicy, Feedback, MessageId};
use shared_application::{DbError, Tx};

use crate::{ConversationRepository, MessageFeedbackRepository, MessageRepository};

#[derive(Clone)]
pub struct FeedbackService<C, M, F>
where
    C: ConversationRepository,
    M: MessageRepository,
    F: MessageFeedbackRepository,
{
    conversations: C,
    messages: M,
    feedback: F,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RatedMessage {
    pub conversation_id: ConversationId,
    pub message_id: MessageId,
    pub feedback: Option<Feedback>,
}

#[derive(Debug, thiserror::Error)]
pub enum SetFeedbackError {
    #[error("not found")]
    NotFound,
    #[error("message does not accept feedback")]
    NotRateable,
    #[error(transparent)]
    Database(#[from] DbError),
}

impl<C, M, F> FeedbackService<C, M, F>
where
    C: ConversationRepository,
    M: MessageRepository,
    F: MessageFeedbackRepository,
{
    pub fn new(conversations: C, messages: M, feedback: F) -> Self {
        Self {
            conversations,
            messages,
            feedback,
        }
    }

    pub async fn set_feedback(
        &self,
        tx: &mut Tx,
        message_id: MessageId,
        feedback: Option<Feedback>,
    ) -> Result<RatedMessage, SetFeedbackError> {
        let user = tx.actor().user_id().ok_or(SetFeedbackError::NotFound)?;
        let message = self
            .messages
            .find(tx, message_id)
            .await?
            .ok_or(SetFeedbackError::NotFound)?;
        let conversation = self
            .conversations
            .find(tx, message.conversation_id())
            .await?
            .ok_or(SetFeedbackError::NotFound)?;
        let access = self
            .conversations
            .find_access_through_project(tx, conversation.id(), user)
            .await?;
        if !ConversationPolicy::can_rate_messages(tx.actor(), &conversation, access) {
            return Err(SetFeedbackError::NotFound);
        }
        if !message.accepts_feedback() {
            return Err(SetFeedbackError::NotRateable);
        }
        match &feedback {
            Some(feedback) => self.feedback.upsert(tx, message_id, user, feedback).await?,
            None => self.feedback.delete(tx, message_id, user).await?,
        }
        Ok(RatedMessage {
            conversation_id: conversation.id(),
            message_id,
            feedback,
        })
    }
}
