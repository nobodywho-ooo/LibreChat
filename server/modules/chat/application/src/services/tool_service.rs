use chat_domain::{CodeRun, Reply, Tool, ToolCall, ToolOutcome, ToolOutput, ToolRequest, WebSource};
use futures::future;
use shared_domain::ProjectId;

use crate::{CodeSandbox, PromptMessage, ToolDefinition, ToolParameter, TurnEvent, WebSearch};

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

pub const RUN_PYTHON_TOOL: ToolDefinition = ToolDefinition {
    name: "run_python",
    description: concat!(
        "Run Python 3 code in this project's sandbox, a Linux machine that keeps its files in ",
        "the working directory /workspace between runs. /workspace holds the project's files, ",
        "which its members also see in the project's file browser: save there what you make for ",
        "them. Files members uploaded can be read but not changed, renamed or deleted, except in ",
        "folders you created; write changed copies under a new name. Use it for calculations, data ",
        "processing, working with these files and anything you would otherwise have to guess. You ",
        "run as an unprivileged user. The code runs as a script: print what ",
        "you need to see. Standard output and standard error are returned, each cut off after ",
        "16 KB. A run is stopped after a time limit. The machine can reach the internet, so ",
        "`pip install` works; packages go to your home directory."
    ),
    parameters: &[ToolParameter {
        name: "code",
        description: "The Python source to run.",
        required: true,
    }],
};

pub const RUN_BASH_TOOL: ToolDefinition = ToolDefinition {
    name: "run_bash",
    description: concat!(
        "Run a Bash script on the same sandbox machine as run_python, in the working directory ",
        "/workspace, which holds the project's files. Use it to find and inspect those files: ",
        "`ls -R`, `find . -name '*.pdf'`, `grep -rn 'term' .`, `head`, `wc`. Tools such as `file` ",
        "and `pdftotext` are missing; read such files with run_python. The same rules apply as for ",
        "run_python: you run as an unprivileged user, files members uploaded can be read but not ",
        "changed except in folders you created, standard output and standard error are returned ",
        "cut off after 16 KB each, and a run is stopped after a time limit."
    ),
    parameters: &[ToolParameter {
        name: "command",
        description: "The Bash script to run.",
        required: true,
    }],
};

#[derive(Clone)]
pub struct ToolService<S: WebSearch, C: CodeSandbox> {
    web_search: Option<S>,
    sandbox: Option<C>,
}

impl<S: WebSearch, C: CodeSandbox> ToolService<S, C> {
    pub fn new(web_search: Option<S>, sandbox: Option<C>) -> Self {
        Self { web_search, sandbox }
    }

    pub fn select_available(&self, requested: &[Tool], project: Option<ProjectId>) -> Vec<Tool> {
        requested
            .iter()
            .copied()
            .filter(|tool| match tool {
                Tool::WebSearch => self.web_search.is_some(),
                Tool::RunCode => self.sandbox.is_some() && project.is_some(),
            })
            .collect()
    }

    pub fn define(&self, tools: &[Tool]) -> Vec<ToolDefinition> {
        tools
            .iter()
            .flat_map(|tool| match tool {
                Tool::WebSearch => vec![WEB_SEARCH_TOOL],
                Tool::RunCode => vec![RUN_PYTHON_TOOL, RUN_BASH_TOOL],
            })
            .collect()
    }

    pub async fn run_calls(
        &self,
        calls: &[ToolCall],
        project: Option<ProjectId>,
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
        let outcomes = future::join_all(calls.iter().map(|call| self.run(&call.request, project))).await;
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

    async fn run(&self, request: &ToolRequest, project: Option<ProjectId>) -> ToolOutcome {
        match request {
            ToolRequest::WebSearch { query } => self.search_web(query).await,
            ToolRequest::RunPython { code } => self.run_python(code, project).await,
            ToolRequest::RunBash { command } => self.run_bash(command, project).await,
        }
    }

    async fn run_python(&self, code: &str, project: Option<ProjectId>) -> ToolOutcome {
        let (Some(sandbox), Some(project)) = (&self.sandbox, project) else {
            return ToolOutcome::Failed;
        };
        match sandbox.run_python(project, code).await {
            Ok(run) => ToolOutcome::Succeeded(ToolOutput::RunPython(run)),
            Err(err) => {
                tracing::warn!(error = %err, "running python failed");
                ToolOutcome::Failed
            }
        }
    }

    async fn run_bash(&self, command: &str, project: Option<ProjectId>) -> ToolOutcome {
        let (Some(sandbox), Some(project)) = (&self.sandbox, project) else {
            return ToolOutcome::Failed;
        };
        match sandbox.run_bash(project, command).await {
            Ok(run) => ToolOutcome::Succeeded(ToolOutput::RunBash(run)),
            Err(err) => {
                tracing::warn!(error = %err, "running bash failed");
                ToolOutcome::Failed
            }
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
            ToolOutcome::Succeeded(ToolOutput::RunPython(run) | ToolOutput::RunBash(run)) => {
                Self::format_code_run(run)
            }
            ToolOutcome::Failed => "The tool call failed.".to_owned(),
        };
        PromptMessage::ToolResult {
            call_id: call_id.to_owned(),
            content,
        }
    }

    fn format_code_run(run: &CodeRun) -> String {
        let status = match (run.timed_out, run.exit_code) {
            (true, _) => "The run was stopped at the time limit.".to_owned(),
            (false, Some(code)) => format!("Exit code: {code}"),
            (false, None) => "The exit code is unknown.".to_owned(),
        };
        format!(
            "{status}\n\n## Standard output\n\n{}\n\n## Standard error\n\n{}",
            run.stdout, run.stderr
        )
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
