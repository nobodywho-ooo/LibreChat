use chat_domain::{
    CodeRun, ContentPart, DriveItem, DriveListing, DriveUnavailable, OneDriveOutput, OneDriveRequest,
    RunBashRequest, SubagentRequest, ToolCall, ToolCallPart, ToolOutcome, ToolOutput, ToolRequest,
    WebSearchRequest, WebSource,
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
    OneDriveSearch { query: String },
    OneDriveList { folder: Option<String> },
    OneDriveImport { file: String, path: Option<String> },
    SpawnSubagent { task: String },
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
    OneDriveItems {
        items: Vec<DriveItemJson>,
        truncated: bool,
    },
    OneDriveImport {
        name: String,
        stdout: String,
        stderr: String,
        exit_code: Option<i64>,
        timed_out: bool,
    },
    OneDriveUnavailable {
        reason: DriveUnavailableJson,
    },
    Subagent {
        answer: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct DriveItemJson {
    id: String,
    name: String,
    location: Option<String>,
    is_folder: bool,
    size: Option<i64>,
    modified_at: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum DriveUnavailableJson {
    NotConnected,
    ConsentMissing,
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
            ToolRequest::WebSearch(WebSearchRequest { query }) => Self::WebSearch { query: query.clone() },
            ToolRequest::RunBash(RunBashRequest { command }) => Self::RunBash {
                command: command.clone(),
            },
            ToolRequest::OneDrive(OneDriveRequest::Search { query }) => {
                Self::OneDriveSearch { query: query.clone() }
            }
            ToolRequest::OneDrive(OneDriveRequest::List { folder }) => Self::OneDriveList {
                folder: folder.clone(),
            },
            ToolRequest::OneDrive(OneDriveRequest::Import { file, path }) => Self::OneDriveImport {
                file: file.clone(),
                path: path.clone(),
            },
            ToolRequest::SpawnSubagent(SubagentRequest { task }) => {
                Self::SpawnSubagent { task: task.clone() }
            }
        }
    }
}

// Replies from before run_bash ran Python; they are shown as the script they ran.
impl From<ToolRequestJson> for ToolRequest {
    fn from(request: ToolRequestJson) -> Self {
        match request {
            ToolRequestJson::WebSearch { query } => Self::WebSearch(WebSearchRequest { query }),
            ToolRequestJson::RunPython { code: command } | ToolRequestJson::RunBash { command } => {
                Self::RunBash(RunBashRequest { command })
            }
            ToolRequestJson::OneDriveSearch { query } => Self::OneDrive(OneDriveRequest::Search { query }),
            ToolRequestJson::OneDriveList { folder } => Self::OneDrive(OneDriveRequest::List { folder }),
            ToolRequestJson::OneDriveImport { file, path } => {
                Self::OneDrive(OneDriveRequest::Import { file, path })
            }
            ToolRequestJson::SpawnSubagent { task } => Self::SpawnSubagent(SubagentRequest { task }),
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
            ToolOutput::WebSearch(sources) => Self::WebSearch {
                sources: sources.iter().map(Into::into).collect(),
            },
            ToolOutput::RunBash(run) => Self::RunBash {
                stdout: run.stdout.clone(),
                stderr: run.stderr.clone(),
                exit_code: run.exit_code,
                timed_out: run.timed_out,
            },
            ToolOutput::OneDrive(OneDriveOutput::Items(listing)) => Self::OneDriveItems {
                items: listing.items.iter().map(Into::into).collect(),
                truncated: listing.truncated,
            },
            ToolOutput::OneDrive(OneDriveOutput::Imported { name, run }) => Self::OneDriveImport {
                name: name.clone(),
                stdout: run.stdout.clone(),
                stderr: run.stderr.clone(),
                exit_code: run.exit_code,
                timed_out: run.timed_out,
            },
            ToolOutput::OneDrive(OneDriveOutput::Unavailable(reason)) => Self::OneDriveUnavailable {
                reason: (*reason).into(),
            },
            ToolOutput::Subagent(answer) => Self::Subagent {
                answer: answer.clone(),
            },
        }
    }
}

impl From<ToolOutputJson> for ToolOutput {
    fn from(output: ToolOutputJson) -> Self {
        match output {
            ToolOutputJson::WebSearch { sources } => {
                Self::WebSearch(sources.into_iter().map(Into::into).collect())
            }
            ToolOutputJson::RunPython {
                stdout,
                stderr,
                exit_code,
                timed_out,
            }
            | ToolOutputJson::RunBash {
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
            ToolOutputJson::OneDriveItems { items, truncated } => {
                Self::OneDrive(OneDriveOutput::Items(DriveListing {
                    items: items.into_iter().map(Into::into).collect(),
                    truncated,
                }))
            }
            ToolOutputJson::OneDriveImport {
                name,
                stdout,
                stderr,
                exit_code,
                timed_out,
            } => Self::OneDrive(OneDriveOutput::Imported {
                name,
                run: CodeRun {
                    stdout,
                    stderr,
                    exit_code,
                    timed_out,
                },
            }),
            ToolOutputJson::OneDriveUnavailable { reason } => {
                Self::OneDrive(OneDriveOutput::Unavailable(reason.into()))
            }
            ToolOutputJson::Subagent { answer } => Self::Subagent(answer),
        }
    }
}

impl From<&DriveItem> for DriveItemJson {
    fn from(item: &DriveItem) -> Self {
        Self {
            id: item.id.clone(),
            name: item.name.clone(),
            location: item.location.clone(),
            is_folder: item.is_folder,
            size: item.size,
            modified_at: item.modified_at.clone(),
        }
    }
}

impl From<DriveItemJson> for DriveItem {
    fn from(item: DriveItemJson) -> Self {
        Self {
            id: item.id,
            name: item.name,
            location: item.location,
            is_folder: item.is_folder,
            size: item.size,
            modified_at: item.modified_at,
        }
    }
}

impl From<DriveUnavailable> for DriveUnavailableJson {
    fn from(reason: DriveUnavailable) -> Self {
        match reason {
            DriveUnavailable::NotConnected => Self::NotConnected,
            DriveUnavailable::ConsentMissing => Self::ConsentMissing,
        }
    }
}

impl From<DriveUnavailableJson> for DriveUnavailable {
    fn from(reason: DriveUnavailableJson) -> Self {
        match reason {
            DriveUnavailableJson::NotConnected => Self::NotConnected,
            DriveUnavailableJson::ConsentMissing => Self::ConsentMissing,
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
