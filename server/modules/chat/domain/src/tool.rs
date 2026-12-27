use crate::{DriveListing, DriveUnavailable, HarnessOutput, HarnessRequest, PartIndex, WebSource};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    WebSearch,
    RunCode,
    OneDrive,
    Subagent,
    Harness,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolCall {
    pub id: String,
    pub request: ToolRequest,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolRequest {
    WebSearch(WebSearchRequest),
    RunBash(RunBashRequest),
    OneDrive(OneDriveRequest),
    SpawnSubagent(SubagentRequest),
    Harness(HarnessRequest),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebSearchRequest {
    pub query: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunBashRequest {
    pub command: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OneDriveRequest {
    Search { query: String },
    List { folder: Option<String> },
    Import { file: String, path: Option<String> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubagentRequest {
    pub task: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolOutput {
    WebSearch(Vec<WebSource>),
    RunBash(CodeRun),
    OneDrive(OneDriveOutput),
    Subagent(String),
    Harness(HarnessOutput),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OneDriveOutput {
    Items(DriveListing),
    Imported { name: String, run: CodeRun },
    Unavailable(DriveUnavailable),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeRun {
    pub stdout: String,
    pub stderr: String,
    pub exit_code: Option<i64>,
    pub timed_out: bool,
}

impl CodeRun {
    pub fn to_report(&self) -> String {
        let status = match (self.timed_out, self.exit_code) {
            (true, _) => "The run was stopped at the time limit.".to_owned(),
            (false, Some(code)) => format!("Exit code: {code}"),
            (false, None) => "The exit code is unknown.".to_owned(),
        };
        format!(
            "{status}\n\n## Standard output\n\n{}\n\n## Standard error\n\n{}",
            self.stdout, self.stderr
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolOutcome {
    Succeeded(ToolOutput),
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolCallPart {
    pub call: ToolCall,
    pub outcome: Option<ToolOutcome>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct PendingToolCall {
    index: PartIndex,
    ordinal: usize,
}

impl PendingToolCall {
    pub(crate) fn new(index: PartIndex, ordinal: usize) -> Self {
        Self { index, ordinal }
    }

    pub fn index(&self) -> PartIndex {
        self.index
    }

    pub fn ordinal(&self) -> usize {
        self.ordinal
    }
}
