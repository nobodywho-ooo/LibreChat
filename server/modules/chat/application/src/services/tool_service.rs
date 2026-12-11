use chat_domain::{Reply, Tool, ToolCall, ToolOutcome, ToolOutput, ToolRequest};
use futures::future;

use crate::{PromptMessage, TurnEvent, WebSearch};

#[derive(Clone)]
pub struct ToolService<S: WebSearch> {
    web_search: Option<S>,
}

impl<S: WebSearch> ToolService<S> {
    pub fn new(web_search: Option<S>) -> Self {
        Self { web_search }
    }

    pub fn select_available(&self, requested: &[Tool]) -> Vec<Tool> {
        requested
            .iter()
            .copied()
            .filter(|tool| match tool {
                Tool::WebSearch => self.web_search.is_some(),
            })
            .collect()
    }

    pub async fn run_calls(
        &self,
        calls: &[ToolCall],
        reply: &mut Reply,
        on_event: &mut (impl FnMut(TurnEvent<'_>) + Send),
    ) -> Vec<PromptMessage> {
        let mut pending = Vec::new();
        for call in calls {
            let started = reply.start_tool_call(call.clone());
            on_event(TurnEvent::ToolCallStarted {
                part: started.index(),
                call,
            });
            pending.push(started);
        }
        let outcomes = future::join_all(calls.iter().map(|call| self.run(&call.request))).await;
        let mut results = Vec::new();
        for ((started, call), outcome) in pending.into_iter().zip(calls).zip(outcomes) {
            on_event(TurnEvent::ToolCallFinished {
                part: started.index(),
                outcome: &outcome,
            });
            results.push(PromptMessage::from_tool_outcome(&call.id, &outcome));
            reply.finish_tool_call(started, outcome);
        }
        results
    }

    async fn run(&self, request: &ToolRequest) -> ToolOutcome {
        match request {
            ToolRequest::WebSearch { query } => self.search_web(query).await,
        }
    }

    async fn search_web(&self, query: &str) -> ToolOutcome {
        let Some(web_search) = &self.web_search else {
            return ToolOutcome::Failed;
        };
        match web_search.search(query).await {
            Ok(sources) => ToolOutcome::Succeeded(ToolOutput::WebSearch { sources }),
            Err(err) => {
                tracing::warn!(error = %err, "web search failed");
                ToolOutcome::Failed
            }
        }
    }
}
