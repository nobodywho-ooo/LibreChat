use chat_domain::{
    CodeRun, ContentPart, ToolCall, ToolCallPart, ToolOutcome, ToolOutput, ToolRequest, WebSource,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum ContentPartJson {
    Text {
        text: String,
    },
    Think {
        think: String,
    },
    Error {
        error: String,
    },
    ToolCall {
        id: String,
        request: ToolRequestJson,
        outcome: Option<ToolOutcomeJson>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "tool", rename_all = "snake_case")]
pub(crate) enum ToolRequestJson {
    WebSearch { query: String },
    RunPython { code: String },
    RunBash { command: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub(crate) enum ToolOutcomeJson {
    Succeeded { output: ToolOutputJson },
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "tool", rename_all = "snake_case")]
pub(crate) enum ToolOutputJson {
    WebSearch {
        sources: Vec<WebSourceJson>,
    },
    RunPython {
        stdout: String,
        stderr: String,
        exit_code: Option<i64>,
        timed_out: bool,
    },
    RunBash {
        stdout: String,
        stderr: String,
        exit_code: Option<i64>,
        timed_out: bool,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct WebSourceJson {
    title: String,
    url: String,
    snippet: String,
    highlights: Vec<String>,
}

impl From<&ContentPart> for ContentPartJson {
    fn from(part: &ContentPart) -> Self {
        match part {
            ContentPart::Text(text) => Self::Text { text: text.clone() },
            ContentPart::Think(think) => Self::Think { think: think.clone() },
            ContentPart::Error(error) => Self::Error { error: error.clone() },
            ContentPart::ToolCall(part) => Self::ToolCall {
                id: part.call.id.clone(),
                request: (&part.call.request).into(),
                outcome: part.outcome.as_ref().map(Into::into),
            },
        }
    }
}

impl From<ContentPartJson> for ContentPart {
    fn from(part: ContentPartJson) -> Self {
        match part {
            ContentPartJson::Text { text } => Self::Text(text),
            ContentPartJson::Think { think } => Self::Think(think),
            ContentPartJson::Error { error } => Self::Error(error),
            ContentPartJson::ToolCall { id, request, outcome } => Self::ToolCall(ToolCallPart {
                call: ToolCall {
                    id,
                    request: request.into(),
                },
                outcome: outcome.map(Into::into),
            }),
        }
    }
}

impl From<&ToolRequest> for ToolRequestJson {
    fn from(request: &ToolRequest) -> Self {
        match request {
            ToolRequest::WebSearch { query } => Self::WebSearch { query: query.clone() },
            ToolRequest::RunPython { code } => Self::RunPython { code: code.clone() },
            ToolRequest::RunBash { command } => Self::RunBash {
                command: command.clone(),
            },
        }
    }
}

impl From<ToolRequestJson> for ToolRequest {
    fn from(request: ToolRequestJson) -> Self {
        match request {
            ToolRequestJson::WebSearch { query } => Self::WebSearch { query },
            ToolRequestJson::RunPython { code } => Self::RunPython { code },
            ToolRequestJson::RunBash { command } => Self::RunBash { command },
        }
    }
}

impl From<&ToolOutcome> for ToolOutcomeJson {
    fn from(outcome: &ToolOutcome) -> Self {
        match outcome {
            ToolOutcome::Succeeded(output) => Self::Succeeded {
                output: output.into(),
            },
            ToolOutcome::Failed => Self::Failed,
        }
    }
}

impl From<ToolOutcomeJson> for ToolOutcome {
    fn from(outcome: ToolOutcomeJson) -> Self {
        match outcome {
            ToolOutcomeJson::Succeeded { output } => Self::Succeeded(output.into()),
            ToolOutcomeJson::Failed => Self::Failed,
        }
    }
}

impl From<&ToolOutput> for ToolOutputJson {
    fn from(output: &ToolOutput) -> Self {
        match output {
            ToolOutput::WebSearch { sources } => Self::WebSearch {
                sources: sources.iter().map(Into::into).collect(),
            },
            ToolOutput::RunPython(run) => Self::RunPython {
                stdout: run.stdout.clone(),
                stderr: run.stderr.clone(),
                exit_code: run.exit_code,
                timed_out: run.timed_out,
            },
            ToolOutput::RunBash(run) => Self::RunBash {
                stdout: run.stdout.clone(),
                stderr: run.stderr.clone(),
                exit_code: run.exit_code,
                timed_out: run.timed_out,
            },
        }
    }
}

impl From<ToolOutputJson> for ToolOutput {
    fn from(output: ToolOutputJson) -> Self {
        match output {
            ToolOutputJson::WebSearch { sources } => Self::WebSearch {
                sources: sources.into_iter().map(Into::into).collect(),
            },
            ToolOutputJson::RunPython {
                stdout,
                stderr,
                exit_code,
                timed_out,
            } => Self::RunPython(CodeRun {
                stdout,
                stderr,
                exit_code,
                timed_out,
            }),
            ToolOutputJson::RunBash {
                stdout,
                stderr,
                exit_code,
                timed_out,
            } => Self::RunBash(CodeRun {
                stdout,
                stderr,
                exit_code,
                timed_out,
            }),
        }
    }
}

impl From<&WebSource> for WebSourceJson {
    fn from(source: &WebSource) -> Self {
        Self {
            title: source.title.clone(),
            url: source.url.clone(),
            snippet: source.snippet.clone(),
            highlights: source.highlights.clone(),
        }
    }
}

impl From<WebSourceJson> for WebSource {
    fn from(source: WebSourceJson) -> Self {
        Self {
            title: source.title,
            url: source.url,
            snippet: source.snippet,
            highlights: source.highlights,
        }
    }
}
