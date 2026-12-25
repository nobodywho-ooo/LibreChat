use crate::{DriveListing, DriveUnavailable, PartIndex, WebSource};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    WebSearch,
    RunCode,
    OneDrive,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolCall {
    pub id: String,
    pub request: ToolRequest,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolRequest {
    WebSearch { query: String },
    RunPython { code: String },
    RunBash { command: String },
    OneDriveSearch { query: String },
    OneDriveList { folder: Option<String> },
    OneDriveImport { file: String, path: Option<String> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolOutput {
    WebSearch { sources: Vec<WebSource> },
    RunPython(CodeRun),
    RunBash(CodeRun),
    OneDriveItems(DriveListing),
    OneDriveImport { name: String, run: CodeRun },
    OneDriveUnavailable(DriveUnavailable),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeRun {
    pub stdout: String,
    pub stderr: String,
    pub exit_code: Option<i64>,
    pub timed_out: bool,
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
