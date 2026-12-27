use std::borrow::Cow;

use chat_domain::{WebSearchRequest, WebSource};
use shared_domain::{ProjectId, UserId};

use crate::{ToolDefinition, ToolFailed, ToolParameter, ToolScope, ToolService, WebSearch};

// The citation rules here and the anchors in `describe` are one contract, and the
// client resolves the same anchors: `turn` counts the searches in a reply, the last number
// is the source's position within that search.
pub const WEB_SEARCH_TOOL: ToolDefinition = ToolDefinition {
    name: "web_search",
    description: Cow::Borrowed(concat!(
        "Search the web for current information or anything beyond your own knowledge. ",
        "For questions you can answer reliably on your own, answer without searching.\n\n",
        "Every result has a citation anchor. Cite every non-obvious fact or quote with the anchor ",
        "right after the statement and its punctuation, written exactly as these escape sequences:\n",
        "- One source: \"Statement.\\ue202turn0search0\"\n",
        "- Several sources: \"Statement.\\ue202turn0search0\\ue202turn0search1\"\n",
        "- A group: \"Statement. \\ue200\\ue202turn0search0\\ue202turn0search1\\ue201\"\n",
        "- A quoted passage: \"\\ue203Cited text.\\ue204\\ue202turn0search0\"\n\n",
        "Never cite with markdown links, [1] or footnotes.",
    )),
    parameters: &[ToolParameter {
        name: "query",
        description: "What to search for.",
        required: true,
    }],
};

#[derive(Clone)]
pub struct WebSearchService<S: WebSearch> {
    search: Option<S>,
}

impl<S: WebSearch> WebSearchService<S> {
    pub fn new(search: Option<S>) -> Self {
        Self { search }
    }
}

impl<S: WebSearch> ToolService for WebSearchService<S> {
    type Request = WebSearchRequest;
    type Output = Vec<WebSource>;

    fn is_enabled(&self, _project: Option<ProjectId>) -> bool {
        self.search.is_some()
    }

    async fn define(&self, _user: UserId) -> Vec<ToolDefinition> {
        vec![WEB_SEARCH_TOOL]
    }

    async fn run(
        &self,
        request: &WebSearchRequest,
        _scope: ToolScope<'_>,
    ) -> Result<Vec<WebSource>, ToolFailed> {
        let Some(search) = &self.search else {
            return Err(ToolFailed);
        };
        search.search(&request.query).await.map_err(|err| {
            tracing::warn!(error = %err, "web search failed");
            ToolFailed
        })
    }

    fn describe(&self, sources: &Vec<WebSource>, ordinal: usize) -> String {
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
