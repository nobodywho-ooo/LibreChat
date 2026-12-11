use chat_domain::{Reply, Tool, ToolCall, ToolOutcome, ToolOutput, ToolRequest, WebSource};
use futures::future;

use crate::{PromptMessage, ToolDefinition, ToolParameter, TurnEvent, WebSearch};

// The citation rules here and the anchors in `format_sources` are one contract, and the
// client resolves the same anchors: `turn` counts the searches in a reply, the last number
// is the source's position within that search.
pub const WEB_SEARCH_TOOL: ToolDefinition = ToolDefinition {
    name: "web_search",
    description: concat!(
        "Search the web for current information or anything beyond your own knowledge. ",
        "For questions you can answer reliably on your own, answer without searching.\n\n",
        "Every result has a citation anchor. Cite every non-obvious fact or quote with the anchor ",
        "right after the statement and its punctuation, written exactly as these escape sequences:\n",
        "- One source: \"Statement.\\ue202turn0search0\"\n",
        "- Several sources: \"Statement.\\ue202turn0search0\\ue202turn0search1\"\n",
        "- A group: \"Statement. \\ue200\\ue202turn0search0\\ue202turn0search1\\ue201\"\n",
        "- A quoted passage: \"\\ue203Cited text.\\ue204\\ue202turn0search0\"\n\n",
        "Never cite with markdown links, [1] or footnotes.",
    ),
    parameters: &[ToolParameter {
        name: "query",
        description: "What to search for.",
        required: true,
    }],
};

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

    pub fn define(&self, tools: &[Tool]) -> Vec<ToolDefinition> {
        tools
            .iter()
            .map(|tool| match tool {
                Tool::WebSearch => WEB_SEARCH_TOOL,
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
                ordinal: started.ordinal(),
                call,
            });
            pending.push(started);
        }
        let outcomes = future::join_all(calls.iter().map(|call| self.run(&call.request))).await;
        let mut results = Vec::new();
        for ((started, call), outcome) in pending.into_iter().zip(calls).zip(outcomes) {
            on_event(TurnEvent::ToolCallFinished {
                part: started.index(),
                ordinal: started.ordinal(),
                call,
                outcome: &outcome,
            });
            results.push(Self::describe_outcome(&call.id, started.ordinal(), &outcome));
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

    fn describe_outcome(call_id: &str, ordinal: usize, outcome: &ToolOutcome) -> PromptMessage {
        let content = match outcome {
            ToolOutcome::Succeeded(ToolOutput::WebSearch { sources }) => {
                Self::format_sources(ordinal, sources)
            }
            ToolOutcome::Failed => "The tool call failed.".to_owned(),
        };
        PromptMessage::ToolResult {
            call_id: call_id.to_owned(),
            content,
        }
    }

    fn format_sources(ordinal: usize, sources: &[WebSource]) -> String {
        if sources.is_empty() {
            return "The search found nothing.".to_owned();
        }
        sources
            .iter()
            .enumerate()
            .map(|(index, source)| {
                let mut lines = vec![
                    format!("# Search {index}: \"{}\"", source.title),
                    format!("Anchor: \\ue202turn{ordinal}search{index}"),
                    format!("URL: {}", source.url),
                    format!("Summary: {}", source.snippet),
                ];
                if !source.highlights.is_empty() {
                    lines.push(format!(
                        "\n## Highlights\n\n{}",
                        source.highlights.join("\n\n---\n\n")
                    ));
                }
                lines.join("\n")
            })
            .collect::<Vec<_>>()
            .join("\n\n")
    }
}
