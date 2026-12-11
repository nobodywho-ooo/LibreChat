use chat_application::ConversationView;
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
            "generating": generating,
        })
    }
}
