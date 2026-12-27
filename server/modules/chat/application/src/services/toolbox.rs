use chat_domain::{
    HarnessRequest, OneDriveRequest, Reply, Tool, ToolCall, ToolOutcome, ToolOutput, ToolRequest,
};
use futures::future::{self, BoxFuture};
use shared_domain::{ProjectId, UserId};

use crate::{
    BashService, HARNESS_ANSWER_TOOL, HARNESS_CANCEL_TOOL, HARNESS_RESULTS_TOOL, HARNESS_STATUS_TOOL,
    HarnessService, ONEDRIVE_IMPORT_TOOL, ONEDRIVE_LIST_TOOL, ONEDRIVE_SEARCH_TOOL, OneDriveService,
    PromptMessage, RUN_BASH_TOOL, SPAWN_SUBAGENT_TOOL, START_HARNESS_NAME, SubagentService, ToolDefinition,
    ToolFailed, ToolRunner, ToolScope, ToolService, TurnEvent, TurnPorts, WEB_SEARCH_TOOL, WebSearchService,
};

#[derive(Clone)]
pub struct Toolbox<P: TurnPorts> {
    web_search: WebSearchService<P::Search>,
    bash: BashService<P::Sandbox>,
    onedrive: OneDriveService<P::Drive, P::Sandbox>,
    subagent: SubagentService<P::Model>,
    harness: HarnessService<P::Harness>,
}

impl<P: TurnPorts> Toolbox<P> {
    pub fn new(
        model: P::Model,
        web_search: Option<P::Search>,
        sandbox: Option<P::Sandbox>,
        onedrive: Option<P::Drive>,
        harness: Option<P::Harness>,
    ) -> Self {
        Self {
            web_search: WebSearchService::new(web_search),
            bash: BashService::new(sandbox.clone()),
            onedrive: OneDriveService::new(onedrive, sandbox),
            subagent: SubagentService::new(model),
            harness: HarnessService::new(harness),
        }
    }

    pub fn select_available(&self, requested: &[Tool], project: Option<ProjectId>) -> Vec<Tool> {
        let mut tools: Vec<Tool> = requested
            .iter()
            .copied()
            .filter(|tool| match tool {
                Tool::WebSearch => self.web_search.is_enabled(project),
                Tool::RunCode => self.bash.is_enabled(project),
                Tool::OneDrive | Tool::Subagent | Tool::Harness => false,
            })
            .collect();
        // OneDrive imports land in the sandbox, so it comes with code, not on its own.
        if tools.contains(&Tool::RunCode) && self.onedrive.is_enabled(project) {
            tools.push(Tool::OneDrive);
            if self.subagent.is_enabled(project) {
                tools.push(Tool::Subagent);
            }
        }
        if self.harness.is_enabled(project) {
            tools.push(Tool::Harness);
        }
        tools
    }

    pub async fn define_available(&self, project: Option<ProjectId>, user: UserId) -> Vec<ToolDefinition> {
        let tools = self.select_available(&[Tool::WebSearch, Tool::RunCode], project);
        self.define(&tools, user).await
    }

    pub fn find_function_name(request: &ToolRequest) -> &'static str {
        match request {
            ToolRequest::WebSearch(_) => WEB_SEARCH_TOOL.name,
            ToolRequest::RunBash(_) => RUN_BASH_TOOL.name,
            ToolRequest::OneDrive(OneDriveRequest::Search { .. }) => ONEDRIVE_SEARCH_TOOL.name,
            ToolRequest::OneDrive(OneDriveRequest::List { .. }) => ONEDRIVE_LIST_TOOL.name,
            ToolRequest::OneDrive(OneDriveRequest::Import { .. }) => ONEDRIVE_IMPORT_TOOL.name,
            ToolRequest::SpawnSubagent(_) => SPAWN_SUBAGENT_TOOL.name,
            ToolRequest::Harness(HarnessRequest::Start { .. }) => START_HARNESS_NAME,
            ToolRequest::Harness(HarnessRequest::Status { .. }) => HARNESS_STATUS_TOOL.name,
            ToolRequest::Harness(HarnessRequest::Answer { .. }) => HARNESS_ANSWER_TOOL.name,
            ToolRequest::Harness(HarnessRequest::Results { .. }) => HARNESS_RESULTS_TOOL.name,
            ToolRequest::Harness(HarnessRequest::Cancel { .. }) => HARNESS_CANCEL_TOOL.name,
        }
    }

    pub async fn define(&self, tools: &[Tool], user: UserId) -> Vec<ToolDefinition> {
        let mut definitions = Vec::new();
        for tool in tools {
            definitions.extend(match tool {
                Tool::WebSearch => self.web_search.define(user).await,
                Tool::RunCode => self.bash.define(user).await,
                Tool::OneDrive => self.onedrive.define(user).await,
                Tool::Subagent => self.subagent.define(user).await,
                Tool::Harness => self.harness.define(user).await,
            });
        }
        definitions
    }

    pub async fn run_calls(
        &self,
        calls: &[ToolCall],
        scope: ToolScope<'_>,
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
        let outcomes = future::join_all(calls.iter().map(|call| self.run(&call.request, scope))).await;
        let mut results = Vec::new();
        for ((started, call), outcome) in pending.into_iter().zip(calls).zip(outcomes) {
            on_event(TurnEvent::ToolCallFinished {
                part: started.index(),
                ordinal: started.ordinal(),
                call,
                outcome: &outcome,
            });
            results.push(self.describe_outcome(&call.id, started.ordinal(), &outcome));
            reply.finish_tool_call(started, outcome);
        }
        results
    }

    pub async fn run_one(
        &self,
        request: &ToolRequest,
        ordinal: usize,
        scope: ToolScope<'_>,
    ) -> (ToolOutcome, String) {
        let outcome = self.run(request, scope).await;
        let content = match self.describe_outcome("", ordinal, &outcome) {
            PromptMessage::ToolResult { content, .. } => content,
            _ => String::new(),
        };
        (outcome, content)
    }

    async fn run(&self, request: &ToolRequest, scope: ToolScope<'_>) -> ToolOutcome {
        match request {
            ToolRequest::WebSearch(request) => {
                Self::to_outcome(self.web_search.run(request, scope).await, ToolOutput::WebSearch)
            }
            ToolRequest::RunBash(request) => {
                Self::to_outcome(self.bash.run(request, scope).await, ToolOutput::RunBash)
            }
            ToolRequest::OneDrive(request) => {
                Self::to_outcome(self.onedrive.run(request, scope).await, ToolOutput::OneDrive)
            }
            ToolRequest::SpawnSubagent(request) => {
                Self::to_outcome(self.subagent.run(request, scope).await, ToolOutput::Subagent)
            }
            ToolRequest::Harness(request) => {
                Self::to_outcome(self.harness.run(request, scope).await, ToolOutput::Harness)
            }
        }
    }

    fn to_outcome<T>(
        result: Result<T, ToolFailed>,
        into_output: impl FnOnce(T) -> ToolOutput,
    ) -> ToolOutcome {
        match result {
            Ok(output) => ToolOutcome::Succeeded(into_output(output)),
            Err(ToolFailed) => ToolOutcome::Failed,
        }
    }

    fn describe_outcome(&self, call_id: &str, ordinal: usize, outcome: &ToolOutcome) -> PromptMessage {
        let content = match outcome {
            ToolOutcome::Succeeded(ToolOutput::WebSearch(sources)) => {
                self.web_search.describe(sources, ordinal)
            }
            ToolOutcome::Succeeded(ToolOutput::RunBash(run)) => self.bash.describe(run, ordinal),
            ToolOutcome::Succeeded(ToolOutput::OneDrive(output)) => self.onedrive.describe(output, ordinal),
            ToolOutcome::Succeeded(ToolOutput::Subagent(answer)) => self.subagent.describe(answer, ordinal),
            ToolOutcome::Succeeded(ToolOutput::Harness(output)) => self.harness.describe(output, ordinal),
            ToolOutcome::Failed => "The tool call failed.".to_owned(),
        };
        PromptMessage::ToolResult {
            call_id: call_id.to_owned(),
            content,
        }
    }
}

impl<P: TurnPorts> ToolRunner for Toolbox<P> {
    fn run_call<'a>(
        &'a self,
        call: &'a ToolCall,
        ordinal: usize,
        scope: ToolScope<'a>,
    ) -> BoxFuture<'a, PromptMessage> {
        Box::pin(async move {
            let outcome = self.run(&call.request, scope).await;
            self.describe_outcome(&call.id, ordinal, &outcome)
        })
    }
}
