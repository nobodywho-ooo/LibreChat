use chat_domain::{Author, ContentPart, Feedback, Message, MessageStatus, ToolOutcome};
use chrono::{DateTime, Utc};
use serde_json::{Value, json};

use super::{ENDPOINT, FeedbackSerializer, ToolSerializer};

const NO_PARENT: &str = "00000000-0000-0000-0000-000000000000";

pub(crate) struct MessageSerializer;

impl MessageSerializer {
    pub(crate) fn serialize(
        message: &Message,
        created_at: Option<DateTime<Utc>>,
        feedback: Option<&Feedback>,
    ) -> Value {
        let (sender, from_user) = match message.author() {
            Author::User(_) => ("User", true),
            Author::Model => ("Assistant", false),
        };
        let mut content = Vec::new();
        let mut attachments = Vec::new();
        let mut ordinal = 0;
        for part in message.content() {
            content.push(Self::serialize_part(part));
            let ContentPart::ToolCall(tool_call) = part else {
                continue;
            };
            if let Some(ToolOutcome::Succeeded(output)) = &tool_call.outcome {
                attachments.extend(ToolSerializer::serialize_attachment(
                    message.conversation_id(),
                    message.id(),
                    ordinal,
                    &tool_call.call,
                    output,
                ));
            }
            ordinal += 1;
        }
        let mut serialized = json!({
            "messageId": message.id().to_string(),
            "conversationId": message.conversation_id().to_string(),
            "parentMessageId": message.parent_id().map_or_else(|| NO_PARENT.to_owned(), |p| p.to_string()),
            "sender": sender,
            "isCreatedByUser": from_user,
            "text": message.extract_text(),
            "content": content,
            "attachments": attachments,
            "endpoint": ENDPOINT,
            "error": message.status() == MessageStatus::Error,
            "unfinished": message.status() == MessageStatus::Unfinished,
        });
        if let Some(created_at) = created_at {
            serialized["createdAt"] = json!(created_at);
        }
        if let Some(feedback) = feedback {
            serialized["feedback"] = FeedbackSerializer::serialize(feedback);
        }
        serialized
    }

    fn serialize_part(part: &ContentPart) -> Value {
        match part {
            ContentPart::Text(text) => json!({ "type": "text", "text": text }),
            ContentPart::Think(think) => json!({ "type": "think", "think": think }),
            ContentPart::Error(error) => json!({ "type": "error", "error": error }),
            ContentPart::ToolCall(part) => ToolSerializer::serialize_part(&part.call, part.outcome.as_ref()),
        }
    }
}
