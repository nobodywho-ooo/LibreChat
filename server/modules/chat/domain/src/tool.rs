use crate::{PartIndex, WebSource};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    WebSearch,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolCall {
    pub id: String,
    pub request: ToolRequest,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolRequest {
    WebSearch { query: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolOutput {
    WebSearch { sources: Vec<WebSource> },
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
}

impl PendingToolCall {
    pub(crate) fn new(index: PartIndex) -> Self {
        Self { index }
    }

    pub fn index(&self) -> PartIndex {
        self.index
    }
}
