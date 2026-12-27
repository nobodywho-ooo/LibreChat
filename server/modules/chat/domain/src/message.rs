use shared_domain::UserId;

use crate::{
    ConversationId, HarnessOutput, HarnessRunId, MessageId, MessageText, ToolCallPart, ToolOutcome,
    ToolOutput,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Author {
    User(UserId),
    Model,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageStatus {
    Complete,
    Unfinished,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContentPart {
    Text(String),
    Think(String),
    Error(String),
    ToolCall(ToolCallPart),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    id: MessageId,
    conversation_id: ConversationId,
    parent_id: Option<MessageId>,
    author: Author,
    content: Vec<ContentPart>,
    status: MessageStatus,
}

impl Message {
    pub fn from_user(
        id: MessageId,
        conversation_id: ConversationId,
        parent_id: Option<MessageId>,
        author: UserId,
        text: MessageText,
    ) -> Self {
        Self {
            id,
            conversation_id,
            parent_id,
            author: Author::User(author),
            content: vec![ContentPart::Text(text.as_str().to_owned())],
            status: MessageStatus::Complete,
        }
    }

    pub(crate) fn from_model(
        id: MessageId,
        conversation_id: ConversationId,
        parent_id: MessageId,
        content: Vec<ContentPart>,
        status: MessageStatus,
    ) -> Self {
        Self {
            id,
            conversation_id,
            parent_id: Some(parent_id),
            author: Author::Model,
            content,
            status,
        }
    }

    pub fn restore(
        id: MessageId,
        conversation_id: ConversationId,
        parent_id: Option<MessageId>,
        author: Author,
        content: Vec<ContentPart>,
        status: MessageStatus,
    ) -> Self {
        Self {
            id,
            conversation_id,
            parent_id,
            author,
            content,
            status,
        }
    }

    pub fn id(&self) -> MessageId {
        self.id
    }

    pub fn conversation_id(&self) -> ConversationId {
        self.conversation_id
    }

    pub fn parent_id(&self) -> Option<MessageId> {
        self.parent_id
    }

    pub fn author(&self) -> &Author {
        &self.author
    }

    pub fn content(&self) -> &[ContentPart] {
        &self.content
    }

    pub fn list_started_harness_runs(&self) -> Vec<HarnessRunId> {
        self.content
            .iter()
            .filter_map(|part| match part {
                ContentPart::ToolCall(ToolCallPart {
                    outcome:
                        Some(ToolOutcome::Succeeded(ToolOutput::Harness(HarnessOutput::Started { run, .. }))),
                    ..
                }) => Some(*run),
                _ => None,
            })
            .collect()
    }

    pub fn status(&self) -> MessageStatus {
        self.status
    }

    pub fn accepts_feedback(&self) -> bool {
        // An errored reply holds an error card, not model output.
        self.author == Author::Model && self.status != MessageStatus::Error
    }

    pub fn extract_text(&self) -> String {
        self.content
            .iter()
            .filter_map(|part| match part {
                ContentPart::Text(text) => Some(text.as_str()),
                ContentPart::Think(_) | ContentPart::Error(_) | ContentPart::ToolCall(_) => None,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message_by(author: Author, status: MessageStatus) -> Message {
        Message::restore(
            MessageId::new(),
            ConversationId::new(),
            None,
            author,
            vec![ContentPart::Text("hi".to_owned())],
            status,
        )
    }

    #[test]
    fn only_model_replies_that_did_not_error_accept_feedback() {
        assert!(message_by(Author::Model, MessageStatus::Complete).accepts_feedback());
        assert!(message_by(Author::Model, MessageStatus::Unfinished).accepts_feedback());
        assert!(!message_by(Author::Model, MessageStatus::Error).accepts_feedback());
        assert!(!message_by(Author::User(UserId::new()), MessageStatus::Complete).accepts_feedback());
    }
}
