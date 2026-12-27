use chat_domain::{HarnessRun, ToolOutcome, ToolRequest};

use crate::{LanguageModel, LanguageModelError, PromptMessage, ToolScope, Toolbox, TurnPorts};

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
pub struct HarnessToolResult {
    pub outcome: ToolOutcome,
    pub text: String,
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
        name: &str,
        request: &ToolRequest,
    ) -> Result<HarnessToolResult, RunHarnessToolError> {
        // Harnesses cannot start harnesses or subagents, whatever their skill lists.
        let delegates = matches!(request, ToolRequest::Harness(_) | ToolRequest::SpawnSubagent(_));
        if delegates || !run.allows_tool(name) {
            return Err(RunHarnessToolError::NotAllowed(name.to_owned()));
        }
        let scope = ToolScope {
            conversation: run.conversation_id(),
            project: Some(run.project_id()),
            user: run.started_by(),
            brief: None,
            tools: &[],
            spawner: None,
        };
        let (outcome, text) = self.tools.run_one(request, scope).await;
        Ok(HarnessToolResult { outcome, text })
    }
}
