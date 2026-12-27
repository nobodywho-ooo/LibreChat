use std::borrow::Cow;

use chat_domain::{
    HarnessOutput, HarnessRequest, HarnessResult, HarnessRunId, HarnessSpec, HarnessState, HarnessStatus,
};
use shared_domain::{ProjectId, UserId};

use crate::{
    HarnessError, HarnessRunKey, HarnessRuntime, HarnessStart, ToolDefinition, ToolFailed, ToolParameter,
    ToolScope, ToolService,
};

pub const START_HARNESS_NAME: &str = "start_harness";

const START_HARNESS_INTRO: &str = concat!(
    "Start a harness: a fixed procedure that runs in the background, outside this conversation, ",
    "and can take minutes to hours. Use one when the user asks for a task a harness below covers. ",
    "Ask the user for missing inputs before starting it. It returns a run id; then tell the user ",
    "in one sentence that it is running and stop, without polling it.\n\nHarnesses:\n",
);

const START_HARNESS_PARAMETERS: &[ToolParameter] = &[
    ToolParameter {
        name: "harness",
        description: "The harness's name from the list.",
        required: true,
    },
    ToolParameter {
        name: "inputs",
        description: "The harness's inputs as a JSON object, as its description says.",
        required: true,
    },
];

const RUN_PARAMETER: ToolParameter = ToolParameter {
    name: "run",
    description: "The run id start_harness returned.",
    required: true,
};

pub const HARNESS_STATUS_TOOL: ToolDefinition = ToolDefinition {
    name: "harness_status",
    description: Cow::Borrowed(concat!(
        "Show how a harness run is going: its phase, progress, and a question if it waits for the ",
        "user. Use it when the user asks about a run."
    )),
    parameters: &[RUN_PARAMETER],
};

pub const HARNESS_ANSWER_TOOL: ToolDefinition = ToolDefinition {
    name: "harness_answer",
    description: Cow::Borrowed(concat!(
        "Pass the user's answer to a harness run that waits for one. Pass their reply word for word; ",
        "never answer on their behalf."
    )),
    parameters: &[
        RUN_PARAMETER,
        ToolParameter {
            name: "text",
            description: "The user's reply, word for word.",
            required: true,
        },
    ],
};

pub const HARNESS_RESULTS_TOOL: ToolDefinition = ToolDefinition {
    name: "harness_results",
    description: Cow::Borrowed(concat!(
        "Get the results of a finished harness run: its summary, its output files and the questions ",
        "it left open. Report them as returned."
    )),
    parameters: &[RUN_PARAMETER],
};

pub const HARNESS_CANCEL_TOOL: ToolDefinition = ToolDefinition {
    name: "harness_cancel",
    description: Cow::Borrowed(concat!(
        "Stop a harness run that has not finished. Only when the user asks to stop or cancel it; ",
        "a stopped run cannot be resumed."
    )),
    parameters: &[RUN_PARAMETER],
};

#[derive(Clone)]
pub struct HarnessService<H: HarnessRuntime> {
    runtime: Option<H>,
}

impl<H: HarnessRuntime> HarnessService<H> {
    pub fn new(runtime: Option<H>) -> Self {
        Self { runtime }
    }

    fn build_start_tool(harnesses: &[HarnessSpec]) -> ToolDefinition {
        let mut description = START_HARNESS_INTRO.to_owned();
        for spec in harnesses {
            description.push_str(&format!(
                "- {}: {} Inputs: {}\n",
                spec.name, spec.description, spec.inputs
            ));
        }
        ToolDefinition {
            name: START_HARNESS_NAME,
            description: Cow::Owned(description),
            parameters: START_HARNESS_PARAMETERS,
        }
    }

    async fn start(
        runtime: &H,
        harness: &str,
        inputs: &str,
        scope: ToolScope<'_>,
    ) -> Result<HarnessOutput, HarnessError> {
        let harnesses = runtime.list_harnesses().await;
        let Some(spec) = harnesses.iter().find(|spec| spec.name == harness) else {
            return Ok(HarnessOutput::UnknownHarness);
        };
        let run = HarnessRunId::new();
        let start = HarnessStart {
            key: HarnessRunKey {
                conversation: scope.conversation,
                run,
            },
            spec: spec.clone(),
            inputs: inputs.to_owned(),
            user: scope.user,
            project: scope.project,
        };
        match runtime.start(start).await {
            Ok(()) => Ok(HarnessOutput::Started {
                run,
                harness: spec.name.clone(),
                guide: spec.guide.clone(),
            }),
            Err(HarnessError::InvalidInputs(reason)) => Ok(HarnessOutput::InvalidInputs(reason)),
            Err(err) => Err(err),
        }
    }

    async fn find_results(runtime: &H, key: HarnessRunKey) -> Result<HarnessOutput, HarnessError> {
        let Some(status) = runtime.find_status(key).await? else {
            return Ok(HarnessOutput::NotFound);
        };
        if status.state != HarnessState::Done {
            return Ok(HarnessOutput::NotFinished(status));
        }
        Ok(match runtime.find_result(key).await? {
            Some(result) => HarnessOutput::Results(result),
            None => HarnessOutput::NotFinished(status),
        })
    }

    fn describe_status(status: &HarnessStatus) -> String {
        let state = match status.state {
            HarnessState::Running => "running",
            HarnessState::WaitingForAnswer => "waiting for the user's answer",
            HarnessState::Done => "done; get its results with harness_results",
            HarnessState::Failed => "failed",
            HarnessState::Cancelled => "cancelled",
        };
        let mut lines = vec![format!("The run is {state}.")];
        if !status.phase.is_empty() {
            lines.push(format!("Phase: {}", status.phase));
        }
        if let Some(progress) = status.progress {
            lines.push(format!("Progress: {progress}%"));
        }
        if let Some(question) = &status.question {
            lines.push(format!(
                "Question for the user, to ask as written and answer with harness_answer: {question}"
            ));
        }
        if let Some(error) = &status.error {
            lines.push(format!("Error: {error}"));
        }
        lines.join("\n")
    }

    fn describe_result(result: &HarnessResult) -> String {
        let mut text = format!("Summary:\n{}", result.summary);
        if !result.outputs.is_empty() {
            text.push_str("\n\nOutput files:\n");
            text.push_str(&Self::format_list(&result.outputs));
        }
        if !result.open_questions.is_empty() {
            text.push_str("\n\nOpen questions:\n");
            text.push_str(&Self::format_list(&result.open_questions));
        }
        text
    }

    fn format_list(items: &[String]) -> String {
        items
            .iter()
            .map(|item| format!("- {item}"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn to_key(run: &str, scope: ToolScope<'_>) -> Option<HarnessRunKey> {
        HarnessRunId::parse(run).map(|run| HarnessRunKey {
            conversation: scope.conversation,
            run,
        })
    }
}

impl<H: HarnessRuntime> ToolService for HarnessService<H> {
    type Request = HarnessRequest;
    type Output = HarnessOutput;

    fn is_enabled(&self, project: Option<ProjectId>) -> bool {
        self.runtime.is_some() && project.is_some()
    }

    async fn define(&self, _user: UserId) -> Vec<ToolDefinition> {
        let Some(runtime) = &self.runtime else {
            return Vec::new();
        };
        let harnesses = runtime.list_harnesses().await;
        if harnesses.is_empty() {
            return Vec::new();
        }
        vec![
            Self::build_start_tool(&harnesses),
            HARNESS_STATUS_TOOL,
            HARNESS_ANSWER_TOOL,
            HARNESS_RESULTS_TOOL,
            HARNESS_CANCEL_TOOL,
        ]
    }

    async fn run(&self, request: &HarnessRequest, scope: ToolScope<'_>) -> Result<HarnessOutput, ToolFailed> {
        let Some(runtime) = &self.runtime else {
            return Err(ToolFailed);
        };
        let output = match request {
            HarnessRequest::Start { harness, inputs } => Self::start(runtime, harness, inputs, scope).await,
            HarnessRequest::Status { run } => match Self::to_key(run, scope) {
                Some(key) => runtime
                    .find_status(key)
                    .await
                    .map(|status| status.map_or(HarnessOutput::NotFound, HarnessOutput::Status)),
                None => Ok(HarnessOutput::NotFound),
            },
            HarnessRequest::Answer { run, text } => match Self::to_key(run, scope) {
                Some(key) => runtime.send_answer(key, text).await.map(|found| {
                    if found {
                        HarnessOutput::Answered
                    } else {
                        HarnessOutput::NotFound
                    }
                }),
                None => Ok(HarnessOutput::NotFound),
            },
            HarnessRequest::Results { run } => match Self::to_key(run, scope) {
                Some(key) => Self::find_results(runtime, key).await,
                None => Ok(HarnessOutput::NotFound),
            },
            HarnessRequest::Cancel { run } => match Self::to_key(run, scope) {
                Some(key) => runtime.cancel(key).await.map(|cancelled| {
                    if cancelled {
                        HarnessOutput::Cancelled
                    } else {
                        HarnessOutput::NotFound
                    }
                }),
                None => Ok(HarnessOutput::NotFound),
            },
        };
        output.map_err(|err| {
            tracing::warn!(error = %err, "harness call failed");
            ToolFailed
        })
    }

    fn describe(&self, output: &HarnessOutput, _ordinal: usize) -> String {
        match output {
            HarnessOutput::Started { run, harness, guide } => {
                let mut text = format!(
                    "Started the {harness} harness as run {run}. It runs in the background. Tell the user \
                     in one sentence that it is running and stop; check it with harness_status only when \
                     the user asks."
                );
                if !guide.trim().is_empty() {
                    text.push_str(&format!("\n\nHow to handle this harness:\n{guide}"));
                }
                text
            }
            HarnessOutput::Status(status) => Self::describe_status(status),
            HarnessOutput::Answered => "The answer was recorded and the run continues.".to_owned(),
            HarnessOutput::Results(result) => Self::describe_result(result),
            HarnessOutput::NotFinished(status) => {
                format!("The run has not finished.\n{}", Self::describe_status(status))
            }
            HarnessOutput::UnknownHarness => {
                "There is no harness with that name; use one listed in start_harness.".to_owned()
            }
            HarnessOutput::InvalidInputs(reason) => format!("The harness rejected the inputs: {reason}"),
            HarnessOutput::Cancelled => "The run was stopped.".to_owned(),
            HarnessOutput::NotFound => "No harness run with that id exists in this conversation.".to_owned(),
        }
    }
}
