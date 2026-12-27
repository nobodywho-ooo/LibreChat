use chat_application::ConversationView;
use chat_domain::HarnessState;
use serde_json::{Value, json};

use super::ENDPOINT;

pub(crate) struct ConversationSerializer;

impl ConversationSerializer {
    pub(crate) fn serialize(conversation: &ConversationView, generating: bool) -> Value {
        json!({
            "conversationId": conversation.id.to_string(),
            "title": conversation.title,
            "endpoint": ENDPOINT,
            "createdAt": conversation.created_at,
            "updatedAt": conversation.updated_at,
            "lastMessageAt": conversation.last_message_at,
            "chatProjectId": conversation.project.map(|project| project.to_string()),
            "generating": generating,
            "harness": conversation.harness.map(|state| match state {
                HarnessState::WaitingForAnswer => "waiting_for_answer",
                _ => "running",
            }),
        })
    }
}
