use crate::{
    ContentPart, ConversationId, Message, MessageId, MessageStatus, PendingToolCall, ToolCall, ToolCallPart,
    ToolOutcome,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PartIndex(pub usize);

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Reply {
    id: MessageId,
    conversation_id: ConversationId,
    parent_id: MessageId,
    content: Vec<ContentPart>,
}

impl Reply {
    pub fn start(id: MessageId, conversation_id: ConversationId, parent_id: MessageId) -> Self {
        Self {
            id,
            conversation_id,
            parent_id,
            content: Vec::new(),
        }
    }

    pub fn id(&self) -> MessageId {
        self.id
    }

    pub fn push_text(&mut self, chunk: &str) -> PartIndex {
        match self.content.last_mut() {
            Some(ContentPart::Text(text)) => text.push_str(chunk),
            _ => self.content.push(ContentPart::Text(chunk.to_owned())),
        }
        self.find_last_part()
    }

    pub fn push_think(&mut self, chunk: &str) -> PartIndex {
        match self.content.last_mut() {
            Some(ContentPart::Think(think)) => think.push_str(chunk),
            _ => self.content.push(ContentPart::Think(chunk.to_owned())),
        }
        self.find_last_part()
    }

    pub fn start_tool_call(&mut self, call: ToolCall) -> PendingToolCall {
        let ordinal = self
            .content
            .iter()
            .filter(|part| matches!(part, ContentPart::ToolCall(_)))
            .count();
        self.content
            .push(ContentPart::ToolCall(ToolCallPart { call, outcome: None }));
        PendingToolCall::new(self.find_last_part(), ordinal)
    }

    pub fn finish_tool_call(&mut self, pending: PendingToolCall, outcome: ToolOutcome) -> PartIndex {
        if let Some(ContentPart::ToolCall(part)) = self.content.get_mut(pending.index().0) {
            part.outcome = Some(outcome);
        }
        pending.index()
    }

    pub fn finish(self) -> Message {
        self.into_message(MessageStatus::Complete)
    }

    pub fn abort(self) -> Message {
        self.into_message(MessageStatus::Unfinished)
    }

    pub fn fail(mut self, error: &str) -> Message {
        self.content.push(ContentPart::Error(error.to_owned()));
        self.into_message(MessageStatus::Error)
    }

    fn find_last_part(&self) -> PartIndex {
        PartIndex(self.content.len() - 1)
    }

    fn into_message(self, status: MessageStatus) -> Message {
        Message::from_model(
            self.id,
            self.conversation_id,
            self.parent_id,
            self.content,
            status,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ToolOutput, ToolRequest, WebSearchRequest, WebSource};

    fn start_reply() -> Reply {
        Reply::start(MessageId::new(), ConversationId::new(), MessageId::new())
    }

    fn search_for(query: &str) -> ToolCall {
        ToolCall {
            id: "call_1".into(),
            request: ToolRequest::WebSearch(WebSearchRequest { query: query.into() }),
        }
    }

    fn find_prague() -> ToolOutput {
        ToolOutput::WebSearch(vec![WebSource {
            title: "Prague".into(),
            url: "https://example.com/prague".into(),
            snippet: "Capital of Czechia".into(),
            highlights: vec!["It has a castle.".into()],
        }])
    }

    #[test]
    fn chunks_of_the_same_kind_merge_and_a_new_kind_opens_a_part() {
        let mut reply = start_reply();
        assert_eq!(reply.push_think("Let me "), PartIndex(0));
        assert_eq!(reply.push_think("think."), PartIndex(0));
        assert_eq!(reply.push_text("Hel"), PartIndex(1));
        assert_eq!(reply.push_text("lo"), PartIndex(1));

        let message = reply.finish();
        assert_eq!(
            message.content(),
            [
                ContentPart::Think("Let me think.".into()),
                ContentPart::Text("Hello".into())
            ]
        );
        assert_eq!(message.status(), MessageStatus::Complete);
        assert_eq!(message.extract_text(), "Hello");
    }

    #[test]
    fn tool_calls_are_numbered_in_the_order_they_start() {
        let mut reply = start_reply();
        let first = reply.start_tool_call(search_for("prague"));
        reply.push_text("And also");
        let second = reply.start_tool_call(search_for("brno"));
        assert_eq!((first.ordinal(), second.ordinal()), (0, 1));
    }

    #[test]
    fn a_tool_call_sits_between_the_text_before_and_after_it() {
        let mut reply = start_reply();
        reply.push_text("Let me look.");
        let pending = reply.start_tool_call(search_for("prague"));
        assert_eq!(pending.index(), PartIndex(1));
        assert_eq!(
            reply.finish_tool_call(pending, ToolOutcome::Succeeded(find_prague())),
            PartIndex(1)
        );
        assert_eq!(reply.push_text("Prague has a castle."), PartIndex(2));

        let message = reply.finish();
        assert_eq!(
            message.content()[1],
            ContentPart::ToolCall(ToolCallPart {
                call: search_for("prague"),
                outcome: Some(ToolOutcome::Succeeded(find_prague())),
            })
        );
        assert_eq!(message.extract_text(), "Let me look.Prague has a castle.");
    }

    #[test]
    fn a_reply_aborted_during_a_tool_call_keeps_the_call_without_an_outcome() {
        let mut reply = start_reply();
        reply.start_tool_call(search_for("prague"));
        assert_eq!(
            reply.abort().content(),
            [ContentPart::ToolCall(ToolCallPart {
                call: search_for("prague"),
                outcome: None,
            })]
        );
    }

    #[test]
    fn an_aborted_reply_keeps_what_arrived() {
        let mut reply = start_reply();
        reply.push_text("Half an ans");
        let message = reply.abort();
        assert_eq!(message.status(), MessageStatus::Unfinished);
        assert_eq!(message.extract_text(), "Half an ans");
    }

    #[test]
    fn a_failed_reply_ends_with_the_error() {
        let mut reply = start_reply();
        reply.push_text("Hel");
        let message = reply.fail("model_unavailable");
        assert_eq!(message.status(), MessageStatus::Error);
        assert_eq!(
            message.content().last(),
            Some(&ContentPart::Error("model_unavailable".into()))
        );
    }
}
