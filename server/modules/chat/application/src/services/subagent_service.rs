use std::borrow::Cow;

use chat_domain::{SubagentRequest, ToolCall};
use futures::StreamExt;
use futures::future;
use shared_domain::{ProjectId, UserId};

use crate::{
    Delta, LanguageModel, LanguageModelError, ModelEvent, PromptMessage, ToolDefinition, ToolFailed,
    ToolParameter, ToolScope, ToolService,
};

const SUBAGENT_INSTRUCTION: &str = "You are a subagent: another assistant gave you the task \
     below and is waiting for your answer. Work on it with your tools until you can answer, then \
     reply with your findings only, complete enough to be used without the conversation you \
     cannot see. Your answer goes to that assistant, not to a person: list the sources you used \
     as plain URLs or file paths, not as citation anchors.";

const MAX_SUBAGENT_ROUNDS: usize = 10;

pub const SPAWN_SUBAGENT_TOOL: ToolDefinition = ToolDefinition {
    name: "spawn_subagent",
    description: Cow::Borrowed(concat!(
        "Hand a task to a subagent: a separate assistant with your other tools and a fresh context ",
        "that sees nothing of this conversation except the task. Use it for work that takes many ",
        "steps or produces long intermediate output, such as searching through files, comparing ",
        "several sources or processing data, so that only its findings come back to you. Write ",
        "the task as a complete brief: what to find or do, what is already known, and what the ",
        "answer should contain. Subagents called together run at the same time."
    )),
    parameters: &[ToolParameter {
        name: "task",
        description: "The complete brief for the subagent.",
        required: true,
    }],
};

#[derive(Default)]
struct CollectedRound {
    text: String,
    tool_calls: Vec<ToolCall>,
}

#[derive(Clone)]
pub struct SubagentService<M: LanguageModel> {
    model: M,
}

impl<M: LanguageModel> SubagentService<M> {
    pub fn new(model: M) -> Self {
        Self { model }
    }

    async fn collect_round(
        &self,
        prompt: Vec<PromptMessage>,
        tools: &[ToolDefinition],
    ) -> Result<CollectedRound, LanguageModelError> {
        let mut events = self.model.stream(prompt, tools).await?;
        let mut round = CollectedRound::default();
        while let Some(event) = events.next().await {
            match event? {
                ModelEvent::Delta(Delta::Text(chunk)) => round.text.push_str(&chunk),
                ModelEvent::Delta(Delta::Think(_)) => {}
                ModelEvent::ToolCall(call) => round.tool_calls.push(call),
            }
        }
        Ok(round)
    }
}

impl<M: LanguageModel> ToolService for SubagentService<M> {
    type Request = SubagentRequest;
    type Output = String;

    fn is_enabled(&self, _project: Option<ProjectId>) -> bool {
        true
    }

    async fn define(&self, _user: UserId) -> Vec<ToolDefinition> {
        vec![SPAWN_SUBAGENT_TOOL]
    }

    async fn run(&self, request: &SubagentRequest, scope: ToolScope<'_>) -> Result<String, ToolFailed> {
        // A subagent's own scope has no spawner and no spawn tool, so only a model that
        // calls a tool it was not offered gets here.
        let Some(spawner) = scope.spawner else {
            return Err(ToolFailed);
        };
        let tools: Vec<ToolDefinition> = scope
            .tools
            .iter()
            .filter(|tool| tool.name != SPAWN_SUBAGENT_TOOL.name)
            .cloned()
            .collect();
        let inner = ToolScope {
            tools: &tools,
            spawner: None,
            ..scope
        };
        let mut system = SUBAGENT_INSTRUCTION.to_owned();
        if let Some(brief) = scope.brief {
            system.push_str("\n\n");
            system.push_str(brief);
        }
        let mut prompt = vec![
            PromptMessage::System(system),
            PromptMessage::User(request.task.clone()),
        ];
        let mut calls_made = 0;
        for round in 1..=MAX_SUBAGENT_ROUNDS {
            // The last round offers no tools, so the subagent answers with what it has found.
            let is_last = round == MAX_SUBAGENT_ROUNDS;
            let offered = if is_last { &[][..] } else { &tools[..] };
            let round = self.collect_round(prompt.clone(), offered).await.map_err(|err| {
                tracing::warn!(error = %err, "subagent generation failed");
                ToolFailed
            })?;
            if round.tool_calls.is_empty() || is_last {
                return Ok(round.text);
            }
            let results = future::join_all(
                round
                    .tool_calls
                    .iter()
                    .enumerate()
                    .map(|(offset, call)| spawner.run_call(call, calls_made + offset, inner)),
            )
            .await;
            calls_made += results.len();
            prompt.push(PromptMessage::Assistant {
                text: round.text,
                tool_calls: round.tool_calls,
            });
            prompt.extend(results);
        }
        Err(ToolFailed)
    }

    fn describe(&self, answer: &String, _ordinal: usize) -> String {
        if answer.trim().is_empty() {
            "The subagent gave no answer.".to_owned()
        } else {
            answer.clone()
        }
    }
}
