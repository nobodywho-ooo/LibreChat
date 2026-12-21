use std::collections::HashMap;

use chat_domain::{
    Conversation, ConversationId, ConversationPolicy, Feedback, MessageId, ProjectAccess, Title,
};
use shared_application::{DbError, Page, PageRequest, Tx};
use shared_domain::{AuditEvent, ConversationsOnProjectDelete, ProjectId};

use crate::{
    ChatJobs, ConversationPorts, ConversationRepository, ConversationView, MessageFeedbackRepository,
    MessageRepository, MessageView, ProjectFilter,
};

#[derive(Clone)]
pub struct ConversationService<P: ConversationPorts> {
    conversations: P::Conversations,
    messages: P::Messages,
    feedback: P::Feedback,
    jobs: P::Jobs,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConversationDetail {
    pub conversation: ConversationView,
    pub messages: Vec<MessageView>,
    pub feedback: HashMap<MessageId, Feedback>,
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MovedConversation {
    pub conversation: ConversationView,
    pub previous_project: Option<ProjectId>,
    pub project: Option<ProjectId>,
}

#[derive(Debug, thiserror::Error)]
pub enum MoveConversationError {
    #[error("not found")]
    NotFound,
    #[error("forbidden")]
    Forbidden,
    #[error(transparent)]
    Database(#[from] DbError),
}

#[derive(Debug, thiserror::Error)]
pub enum RemoveProjectConversationsError {
    #[error("forbidden")]
    Forbidden,
    #[error(transparent)]
    Database(#[from] DbError),
}

impl<P: ConversationPorts> ConversationService<P> {
    pub fn new(
        conversations: P::Conversations,
        messages: P::Messages,
        feedback: P::Feedback,
        jobs: P::Jobs,
    ) -> Self {
        Self {
            conversations,
            messages,
            feedback,
            jobs,
        }
    }

    pub async fn list(
        &self,
        tx: &mut Tx,
        filter: ProjectFilter,
        page: PageRequest,
    ) -> Result<Page<ConversationView>, ListConversationsError> {
        let Some(user) = tx.actor().user_id() else {
            return Err(ListConversationsError::Forbidden);
        };
        let rows = self
            .conversations
            .list_visible_to(tx, user, filter, page.after, page.count_rows_to_fetch())
            .await?;
        Ok(Page::from_rows(rows, page, ConversationView::to_cursor))
    }

    pub async fn get_detail(
        &self,
        tx: &mut Tx,
        id: ConversationId,
    ) -> Result<ConversationDetail, GetConversationError> {
        let Some(user) = tx.actor().user_id() else {
            return Err(GetConversationError::NotFound);
        };
        if self.find_readable(tx, id).await?.is_none() {
            return Err(GetConversationError::NotFound);
        }
        let conversation = self
            .conversations
            .find_view(tx, id)
            .await?
            .ok_or(GetConversationError::NotFound)?;
        let messages = self.messages.list_by_conversation(tx, id).await?;
        let feedback = self
            .feedback
            .list_by_conversation_and_user(tx, id, user)
            .await?
            .into_iter()
            .collect();
        Ok(ConversationDetail {
            conversation,
            messages,
            feedback,
        })
    }

    pub async fn rename(
        &self,
        tx: &mut Tx,
        id: ConversationId,
        title: Title,
    ) -> Result<Conversation, RenameConversationError> {
        let access = self.find_access(tx, id).await?;
        let mut conversation = self
            .conversations
            .find_for_update(tx, id)
            .await?
            .filter(|c| ConversationPolicy::can_rename(tx.actor(), c, access))
            .ok_or(RenameConversationError::NotFound)?;
        let old_title = conversation.title().cloned();
        if old_title.as_ref() == Some(&title) {
            return Ok(conversation);
        }
        conversation.rename(title.clone());
        self.conversations.save_title(tx, &conversation).await?;
        let event = AuditEvent::ConversationRenamed {
            conversation: id,
            project: self.conversations.find_project(tx, id).await?,
            old_title: old_title.map(|t| t.as_str().to_owned()),
            new_title: title.as_str().to_owned(),
        };
        self.jobs.enqueue_audit_entry(tx, event).await?;
        Ok(conversation)
    }

    pub async fn delete(
        &self,
        tx: &mut Tx,
        id: ConversationId,
    ) -> Result<Conversation, DeleteConversationError> {
        let access = self.find_access(tx, id).await?;
        let conversation = self
            .conversations
            .find_for_update(tx, id)
            .await?
            .filter(|c| ConversationPolicy::can_read(tx.actor(), c, access))
            .ok_or(DeleteConversationError::NotFound)?;
        if !ConversationPolicy::can_delete(tx.actor(), &conversation) {
            return Err(DeleteConversationError::Forbidden);
        }
        let project = self.conversations.find_project(tx, id).await?;
        self.conversations.delete(tx, id).await?;
        let event = AuditEvent::ConversationDeleted {
            conversation: id,
            project,
            title: conversation.title().map(|t| t.as_str().to_owned()),
        };
        self.jobs.enqueue_audit_entry(tx, event).await?;
        Ok(conversation)
    }

    pub async fn move_to_project(
        &self,
        tx: &mut Tx,
        id: ConversationId,
        project: Option<ProjectId>,
    ) -> Result<MovedConversation, MoveConversationError> {
        let access = self.find_access(tx, id).await?;
        let conversation = self
            .conversations
            .find_for_update(tx, id)
            .await?
            .filter(|c| ConversationPolicy::can_read(tx.actor(), c, access))
            .ok_or(MoveConversationError::NotFound)?;
        let target = match (project, tx.actor().user_id()) {
            (Some(project), Some(user)) => {
                Some(self.conversations.find_project_access(tx, project, user).await?)
            }
            (Some(_), None) => Some(ProjectAccess::None),
            (None, _) => None,
        };
        if !ConversationPolicy::can_move_to_project(tx.actor(), &conversation, target) {
            return Err(MoveConversationError::Forbidden);
        }
        let previous_project = self.conversations.find_project(tx, id).await?;
        self.conversations.set_project(tx, id, project).await?;
        if previous_project != project {
            let event = AuditEvent::ConversationMoved {
                conversation: id,
                from: previous_project,
                to: project,
            };
            self.jobs.enqueue_audit_entry(tx, event).await?;
        }
        let conversation = self
            .conversations
            .find_view(tx, id)
            .await?
            .ok_or(MoveConversationError::NotFound)?;
        Ok(MovedConversation {
            conversation,
            previous_project,
            project,
        })
    }

    pub async fn remove_by_project(
        &self,
        tx: &mut Tx,
        project: ProjectId,
        choice: ConversationsOnProjectDelete,
    ) -> Result<Vec<ConversationId>, RemoveProjectConversationsError> {
        if !ConversationPolicy::can_remove_by_project(tx.actor()) {
            return Err(RemoveProjectConversationsError::Forbidden);
        }
        let deleted = match choice {
            ConversationsOnProjectDelete::Delete => self.conversations.delete_by_project(tx, project).await?,
            ConversationsOnProjectDelete::Archive => {
                self.conversations.archive_by_project(tx, project).await?;
                Vec::new()
            }
        };
        self.conversations.unlink_project(tx, project).await?;
        Ok(deleted)
    }

    async fn find_readable(&self, tx: &mut Tx, id: ConversationId) -> Result<Option<Conversation>, DbError> {
        let access = self.find_access(tx, id).await?;
        Ok(self
            .conversations
            .find(tx, id)
            .await?
            .filter(|c| ConversationPolicy::can_read(tx.actor(), c, access)))
    }

    async fn find_access(&self, tx: &mut Tx, id: ConversationId) -> Result<ProjectAccess, DbError> {
        match tx.actor().user_id() {
            Some(user) => self.conversations.find_access_through_project(tx, id, user).await,
            None => Ok(ProjectAccess::None),
        }
    }
}
