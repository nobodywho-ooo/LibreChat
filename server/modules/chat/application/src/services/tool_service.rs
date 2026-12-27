use std::future::Future;

use chat_domain::ToolCall;
use futures::future::BoxFuture;
use shared_domain::{ConversationId, ProjectId, UserId};

use crate::{PromptMessage, ToolDefinition};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolFailed;

#[derive(Clone, Copy)]
pub struct ToolScope<'a> {
    pub conversation: ConversationId,
    pub project: Option<ProjectId>,
    pub user: UserId,
    pub brief: Option<&'a str>,
    pub tools: &'a [ToolDefinition],
    pub spawner: Option<&'a dyn ToolRunner>,
}

pub trait ToolRunner: Send + Sync {
    fn run_call<'a>(
        &'a self,
        call: &'a ToolCall,
        ordinal: usize,
        scope: ToolScope<'a>,
    ) -> BoxFuture<'a, PromptMessage>;
}

pub trait ToolService: Send + Sync {
    type Request: Send + Sync;
    type Output: Send;

    fn is_enabled(&self, project: Option<ProjectId>) -> bool;

    fn define(&self, user: UserId) -> impl Future<Output = Vec<ToolDefinition>> + Send;

    fn run(
        &self,
        request: &Self::Request,
        scope: ToolScope<'_>,
    ) -> impl Future<Output = Result<Self::Output, ToolFailed>> + Send;

    fn describe(&self, output: &Self::Output, ordinal: usize) -> String;
}
