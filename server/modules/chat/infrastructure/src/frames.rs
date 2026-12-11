use std::sync::Arc;

use chat_application::{CompletedTurn, ConversationView, Delta};
use chat_domain::{
    Author, ContentPart, ConversationId, Feedback, Message, MessageId, MessageStatus, PartIndex, Title,
};
use serde_json::{Value, json};

use crate::feedback_json::FeedbackJson;
use crate::repositories::ContentPartJson;

pub const ENDPOINT: &str = "vllm";

const NO_PARENT: &str = "00000000-0000-0000-0000-000000000000";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameEvent {
    Message,
    Error,
}

impl FrameEvent {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Message => "message",
            Self::Error => "error",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Frame {
    pub event: FrameEvent,
    pub data: Arc<str>,
}

impl Frame {
    fn encode(data: &Value) -> Self {
        Self {
            event: FrameEvent::Message,
            data: data.to_string().into(),
        }
    }

    pub fn encode_created(user_message: &Message) -> Frame {
        Frame::encode(&json!({
            "created": true,
            "streamId": user_message.conversation_id().to_string(),
            "message": ClientJson::serialize_message(user_message, None),
        }))
    }

    pub fn encode_run_step(reply_id: MessageId, part: PartIndex) -> Frame {
        Frame::encode(&json!({
            "event": "on_run_step",
            "data": {
                "id": Self::format_step_id(reply_id, part),
                "runId": reply_id.to_string(),
                "index": part.0,
                "type": "message_creation",
                "stepDetails": {
                    "type": "message_creation",
                    "message_creation": { "message_id": reply_id.to_string() },
                },
            },
        }))
    }

    pub fn encode_delta(reply_id: MessageId, part: PartIndex, delta: &Delta) -> Frame {
        let (event, content) = match delta {
            Delta::Text(text) => ("on_message_delta", json!({ "type": "text", "text": text })),
            Delta::Think(think) => ("on_reasoning_delta", json!({ "type": "think", "think": think })),
        };
        Frame::encode(&json!({
            "event": event,
            "data": { "id": Self::format_step_id(reply_id, part), "delta": { "content": [content] } },
        }))
    }

    pub fn encode_title(conversation_id: ConversationId, title: &Title) -> Frame {
        Frame::encode(&json!({
            "event": "title",
            "data": { "conversationId": conversation_id.to_string(), "title": title.as_str() },
        }))
    }

    pub fn encode_final(user_message: &Message, turn: &CompletedTurn) -> Frame {
        let mut frame = json!({
            "final": true,
            "conversation": ClientJson::serialize_conversation(&turn.conversation, false),
            "title": turn.conversation.title,
            "requestMessage": ClientJson::serialize_message(user_message, None),
            "responseMessage": ClientJson::serialize_message(&turn.reply, None),
        });
        if turn.reply.status() == MessageStatus::Unfinished {
            frame["aborted"] = json!(true);
        }
        Frame::encode(&frame)
    }

    pub fn encode_error(message: &str) -> Frame {
        Frame {
            event: FrameEvent::Error,
            data: json!({ "error": message }).to_string().into(),
        }
    }

    fn format_step_id(reply_id: MessageId, part: PartIndex) -> String {
        format!("{reply_id}_{}", part.0)
    }
}

pub(crate) struct ClientJson;

impl ClientJson {
    pub(crate) fn serialize_message(message: &Message, feedback: Option<&Feedback>) -> Value {
        let (sender, from_user) = match message.author() {
            Author::User(_) => ("User", true),
            Author::Model => ("Assistant", false),
        };
        let content: Vec<ContentPartJson> = message
            .content()
            .iter()
            .filter(|part| !matches!(part, ContentPart::ToolCall(_)))
            .map(Into::into)
            .collect();
        let mut json = json!({
            "messageId": message.id().to_string(),
            "conversationId": message.conversation_id().to_string(),
            "parentMessageId": message.parent_id().map_or_else(|| NO_PARENT.to_owned(), |p| p.to_string()),
            "sender": sender,
            "isCreatedByUser": from_user,
            "text": message.extract_text(),
            "content": content,
            "endpoint": ENDPOINT,
            "error": message.status() == MessageStatus::Error,
            "unfinished": message.status() == MessageStatus::Unfinished,
        });
        if let Some(feedback) = feedback {
            json["feedback"] = json!(FeedbackJson::from(feedback));
        }
        json
    }

    pub(crate) fn serialize_conversation(conversation: &ConversationView, generating: bool) -> Value {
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
