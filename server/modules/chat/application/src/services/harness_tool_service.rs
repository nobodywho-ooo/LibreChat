use std::sync::{Mutex, PoisonError};

use chat_domain::{HarnessRun, ToolCall, ToolOutcome, ToolRequest};
use chrono::{DateTime, Utc};
use futures::future::BoxFuture;

use crate::{
    HARNESS_ANSWER_TOOL, HARNESS_CANCEL_TOOL, HARNESS_RESULTS_TOOL, HARNESS_STATUS_TOOL, LanguageModel,
    LanguageModelError, PromptMessage, START_HARNESS_NAME, ToolDefinition, ToolRunner, ToolScope, Toolbox,
    TurnPorts,
};

// Harnesses never start harnesses, whatever their skill lists.
const HARNESS_TOOLS: [&str; 5] = [
    START_HARNESS_NAME,
    HARNESS_CANCEL_TOOL.name,
    HARNESS_STATUS_TOOL.name,
    HARNESS_ANSWER_TOOL.name,
    HARNESS_RESULTS_TOOL.name,
];

#[derive(Clone)]
pub struct HarnessToolService<P: TurnPorts> {
    model: P::Model,
    tools: Toolbox<P>,
}

#[derive(Debug, Clone)]
pub struct HarnessCompletion {
    pub system: Option<String>,
    pub prompt: String,
    pub schema: Option<String>,
}

#[derive(Debug, Clone)]
pub struct RecordedToolCall {
    pub request: ToolRequest,
    pub name: &'static str,
    pub outcome: ToolOutcome,
    pub text: String,
    pub started_at: DateTime<Utc>,
    pub finished_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct HarnessToolResult {
    pub outcome: ToolOutcome,
    pub text: String,
    pub calls: Vec<RecordedToolCall>,
}

#[derive(Debug, thiserror::Error)]
pub enum RunHarnessToolError {
    #[error("the harness may not call {0}")]
    NotAllowed(String),
}

impl<P: TurnPorts> HarnessToolService<P> {
    pub fn new(model: P::Model, tools: Toolbox<P>) -> Self {
        Self { model, tools }
    }

    // Runs between the transactions that load the run and record the call: the model is
    // an external system, so no transaction stays open while it answers.
    pub async fn complete(&self, completion: HarnessCompletion) -> Result<String, LanguageModelError> {
        let mut prompt = Vec::new();
        if let Some(system) = completion.system {
            prompt.push(PromptMessage::System(system));
        }
        prompt.push(PromptMessage::User(completion.prompt));
        self.model.generate(prompt, completion.schema.as_deref()).await
    }

    pub async fn run_tool(
        &self,
        run: &HarnessRun,
        request: &ToolRequest,
    ) -> Result<HarnessToolResult, RunHarnessToolError> {
        let allowed: Vec<String> = run
            .parts()
            .allowed_tools
            .iter()
            .filter(|name| !HARNESS_TOOLS.contains(&name.as_str()))
            .cloned()
            .collect();
        let name = Toolbox::<P>::find_function_name(request);
        if !allowed.iter().any(|allowed| allowed == name) {
            return Err(RunHarnessToolError::NotAllowed(name.to_owned()));
        }
        let definitions: Vec<ToolDefinition> = self
            .tools
            .define_available(Some(run.project_id()), run.started_by())
            .await
            .into_iter()
            .filter(|definition| allowed.iter().any(|name| name == definition.name))
            .collect();
        let runner = RecordingRunner {
            tools: &self.tools,
            allowed: &allowed,
            calls: Mutex::default(),
        };
        let scope = ToolScope {
            conversation: run.conversation_id(),
            project: Some(run.project_id()),
            user: run.started_by(),
            brief: None,
            tools: &definitions,
            spawner: Some(&runner),
        };
        let call = ToolCall {
            id: "harness".to_owned(),
            request: request.clone(),
        };
        let (outcome, text) = runner.run(&call, 0, scope).await;
        let calls = runner.calls.into_inner().unwrap_or_else(PoisonError::into_inner);
        Ok(HarnessToolResult { outcome, text, calls })
    }
}

struct RecordingRunner<'a, P: TurnPorts> {
    tools: &'a Toolbox<P>,
    allowed: &'a [String],
    calls: Mutex<Vec<RecordedToolCall>>,
}

impl<P: TurnPorts> RecordingRunner<'_, P> {
    async fn run(&self, call: &ToolCall, ordinal: usize, scope: ToolScope<'_>) -> (ToolOutcome, String) {
        let name = Toolbox::<P>::find_function_name(&call.request);
        let started_at = Utc::now();
        let (outcome, text) = if self.allowed.iter().any(|allowed| allowed == name) {
            self.tools.run_one(&call.request, ordinal, scope).await
        } else {
            (ToolOutcome::Failed, format!("{name} is not available to you."))
        };
        self.calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(RecordedToolCall {
                request: call.request.clone(),
                name,
                outcome: outcome.clone(),
                text: text.clone(),
                started_at,
                finished_at: Utc::now(),
            });
        (outcome, text)
    }
}

impl<P: TurnPorts> ToolRunner for RecordingRunner<'_, P> {
    fn run_call<'a>(
        &'a self,
        call: &'a ToolCall,
        ordinal: usize,
        scope: ToolScope<'a>,
    ) -> BoxFuture<'a, PromptMessage> {
        Box::pin(async move {
            let (_, content) = self.run(call, ordinal, scope).await;
            PromptMessage::ToolResult {
                call_id: call.id.clone(),
                content,
            }
        })
    }
}
