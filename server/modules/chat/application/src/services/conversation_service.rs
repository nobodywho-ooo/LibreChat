use chat_domain::{Conversation, ConversationId, ConversationPolicy, Title};
use shared_application::{DbError, Tx};

use crate::{ConversationCursor, ConversationRepository, ConversationView, MessageRepository, MessageView};

#[derive(Clone)]
pub struct ConversationService<C: ConversationRepository, M: MessageRepository> {
    conversations: C,
    messages: M,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConversationDetail {
    pub conversation: ConversationView,
    pub messages: Vec<MessageView>,
}

#[derive(Debug, thiserror::Error)]
pub enum ListConversationsError {
    #[error("forbidden")]
    Forbidden,
    #[error(transparent)]
    Database(#[from] DbError),
}

#[derive(Debug, thiserror::Error)]
pub enum GetConversationError {
    #[error("not found")]
    NotFound,
    #[error(transparent)]
    Database(#[from] DbError),
}

#[derive(Debug, thiserror::Error)]
pub enum RenameConversationError {
    #[error("not found")]
    NotFound,
    #[error(transparent)]
    Database(#[from] DbError),
}

#[derive(Debug, thiserror::Error)]
pub enum DeleteConversationError {
    #[error("not found")]
    NotFound,
    #[error("forbidden")]
    Forbidden,
    #[error(transparent)]
    Database(#[from] DbError),
}

impl<C: ConversationRepository, M: MessageRepository> ConversationService<C, M> {
    pub fn new(conversations: C, messages: M) -> Self {
        Self {
            conversations,
            messages,
        }
    }

    pub async fn list(
        &self,
        tx: &mut Tx,
        after: Option<ConversationCursor>,
        limit: u32,
    ) -> Result<Vec<ConversationView>, ListConversationsError> {
        let Some(user) = tx.actor().user_id() else {
            return Err(ListConversationsError::Forbidden);
        };
        Ok(self
            .conversations
            .list_by_participant(tx, user, after, limit)
            .await?)
    }

    pub async fn get_detail(
        &self,
        tx: &mut Tx,
        id: ConversationId,
    ) -> Result<ConversationDetail, GetConversationError> {
        if self.find_readable(tx, id).await?.is_none() {
            return Err(GetConversationError::NotFound);
        }
        let conversation = self
            .conversations
            .find_view(tx, id)
            .await?
            .ok_or(GetConversationError::NotFound)?;
        let messages = self.messages.list_by_conversation(tx, id).await?;
        Ok(ConversationDetail {
            conversation,
            messages,
        })
    }

    pub async fn rename(
        &self,
        tx: &mut Tx,
        id: ConversationId,
        title: Title,
    ) -> Result<Conversation, RenameConversationError> {
        let mut conversation = self
            .conversations
            .find_for_update(tx, id)
            .await?
            .filter(|c| ConversationPolicy::can_rename(tx.actor(), c))
            .ok_or(RenameConversationError::NotFound)?;
        conversation.rename(title);
        self.conversations.save_title(tx, &conversation).await?;
        Ok(conversation)
    }

    pub async fn delete(
        &self,
        tx: &mut Tx,
        id: ConversationId,
    ) -> Result<Conversation, DeleteConversationError> {
        let conversation = self
            .conversations
            .find_for_update(tx, id)
            .await?
            .filter(|c| ConversationPolicy::can_read(tx.actor(), c))
            .ok_or(DeleteConversationError::NotFound)?;
        if !ConversationPolicy::can_delete(tx.actor(), &conversation) {
            return Err(DeleteConversationError::Forbidden);
        }
        self.conversations.delete(tx, id).await?;
        Ok(conversation)
    }

    async fn find_readable(&self, tx: &mut Tx, id: ConversationId) -> Result<Option<Conversation>, DbError> {
        Ok(self
            .conversations
            .find(tx, id)
            .await?
            .filter(|c| ConversationPolicy::can_read(tx.actor(), c)))
    }
}
