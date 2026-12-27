use std::path::Path;
use std::sync::Arc;

use chat_application::{HarnessError, HarnessRunKey, HarnessRuntime, HarnessStart};
use chat_domain::{HarnessResult, HarnessSpec, HarnessState, HarnessStatus};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use temporalio_client::errors::WorkflowInteractionError;
use temporalio_client::{
    Client, UntypedQuery, UntypedSignal, UntypedWorkflow, WorkflowDescribeOptions, WorkflowExecutionStatus,
    WorkflowGetResultOptions, WorkflowHandle, WorkflowQueryOptions, WorkflowSignalOptions,
    WorkflowStartOptions,
};
use temporalio_common::data_converters::{PayloadConverter, RawValue};

const STATUS_QUERY: &str = "status";
const ANSWER_SIGNAL: &str = "answer";

#[derive(Deserialize)]
struct StatusJson {
    state: StateJson,
    #[serde(default)]
    phase: String,
    progress: Option<u8>,
    question: Option<String>,
    error: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum StateJson {
    Running,
    WaitingForAnswer,
    Done,
    Failed,
}

#[derive(Deserialize)]
struct ResultJson {
    summary: String,
    #[serde(default)]
    outputs: Vec<String>,
    #[serde(default)]
    open_questions: Vec<String>,
}

#[derive(Clone)]
pub struct TemporalHarnessRuntime {
    client: Client,
    harnesses: Arc<[HarnessSpec]>,
}

impl TemporalHarnessRuntime {
    pub fn new(client: Client, harnesses: Vec<HarnessSpec>) -> Self {
        Self {
            client,
            harnesses: harnesses.into(),
        }
    }

    pub fn read_harnesses(path: &Path) -> Result<Vec<HarnessSpec>, HarnessError> {
        let text = std::fs::read_to_string(path).map_err(Self::to_error)?;
        serde_json::from_str(&text).map_err(Self::to_error)
    }

    fn find_handle(&self, key: HarnessRunKey) -> WorkflowHandle<Client, UntypedWorkflow> {
        self.client
            .get_workflow_handle::<UntypedWorkflow>(Self::format_workflow_id(key))
    }

    async fn find_execution_status(
        &self,
        handle: &WorkflowHandle<Client, UntypedWorkflow>,
    ) -> Result<Option<WorkflowExecutionStatus>, HarnessError> {
        match handle.describe(WorkflowDescribeOptions::default()).await {
            Ok(description) => Ok(Some(description.status())),
            Err(WorkflowInteractionError::NotFound(_)) => Ok(None),
            Err(err) => Err(Self::to_error(err)),
        }
    }

    // A run's id includes its conversation's, so a conversation can only reach its own runs.
    fn format_workflow_id(key: HarnessRunKey) -> String {
        format!("harness-{}-{}", key.conversation, key.run)
    }

    fn to_raw(value: &Value) -> RawValue {
        RawValue::from_value(value, &PayloadConverter::default())
    }

    fn from_raw<T: DeserializeOwned>(raw: RawValue) -> Result<T, HarnessError> {
        let payload = raw
            .payloads
            .into_iter()
            .next()
            .ok_or_else(|| HarnessError::Failed("the harness returned no value".to_owned()))?;
        serde_json::from_slice(&payload.data).map_err(Self::to_error)
    }

    fn to_status(status: StatusJson) -> HarnessStatus {
        HarnessStatus {
            state: match status.state {
                StateJson::Running => HarnessState::Running,
                StateJson::WaitingForAnswer => HarnessState::WaitingForAnswer,
                StateJson::Done => HarnessState::Done,
                StateJson::Failed => HarnessState::Failed,
            },
            phase: status.phase,
            progress: status.progress.map(|progress| progress.min(100)),
            question: status.question,
            error: status.error,
        }
    }

    fn describe_closed(status: WorkflowExecutionStatus) -> HarnessStatus {
        let (state, error) = match status {
            WorkflowExecutionStatus::Completed => (HarnessState::Done, None),
            other => (HarnessState::Failed, Some(format!("the run ended as {other:?}"))),
        };
        HarnessStatus {
            state,
            phase: String::new(),
            progress: None,
            question: None,
            error,
        }
    }

    fn to_error(err: impl std::fmt::Display) -> HarnessError {
        HarnessError::Failed(err.to_string())
    }
}

impl HarnessRuntime for TemporalHarnessRuntime {
    fn list_harnesses(&self) -> &[HarnessSpec] {
        &self.harnesses
    }

    async fn start(&self, start: HarnessStart) -> Result<(), HarnessError> {
        let inputs: Value = serde_json::from_str(&start.inputs)
            .map_err(|err| HarnessError::InvalidInputs(err.to_string()))?;
        if !inputs.is_object() {
            return Err(HarnessError::InvalidInputs(
                "the inputs must be a JSON object".to_owned(),
            ));
        }
        let input = json!({
            "run_id": start.key.run.to_string(),
            "conversation_id": start.key.conversation.to_string(),
            "user_id": start.user.to_string(),
            "project_id": start.project.map(|project| project.to_string()),
            "inputs": inputs,
        });
        let options =
            WorkflowStartOptions::new(start.spec.task_queue, Self::format_workflow_id(start.key)).build();
        self.client
            .start_workflow(
                UntypedWorkflow::new(start.spec.workflow),
                Self::to_raw(&input),
                options,
            )
            .await
            .map_err(Self::to_error)?;
        Ok(())
    }

    async fn find_status(&self, key: HarnessRunKey) -> Result<Option<HarnessStatus>, HarnessError> {
        let handle = self.find_handle(key);
        match self.find_execution_status(&handle).await? {
            None => Ok(None),
            Some(WorkflowExecutionStatus::Running) => {
                let raw = handle
                    .query(
                        UntypedQuery::new(STATUS_QUERY),
                        RawValue::new(Vec::new()),
                        WorkflowQueryOptions::default(),
                    )
                    .await
                    .map_err(Self::to_error)?;
                Ok(Some(Self::to_status(Self::from_raw(raw)?)))
            }
            Some(closed) => Ok(Some(Self::describe_closed(closed))),
        }
    }

    async fn send_answer(&self, key: HarnessRunKey, text: &str) -> Result<bool, HarnessError> {
        let handle = self.find_handle(key);
        if self.find_execution_status(&handle).await? != Some(WorkflowExecutionStatus::Running) {
            return Ok(false);
        }
        handle
            .signal(
                UntypedSignal::new(ANSWER_SIGNAL),
                Self::to_raw(&Value::String(text.to_owned())),
                WorkflowSignalOptions::default(),
            )
            .await
            .map_err(Self::to_error)?;
        Ok(true)
    }

    async fn find_result(&self, key: HarnessRunKey) -> Result<Option<HarnessResult>, HarnessError> {
        let handle = self.find_handle(key);
        if self.find_execution_status(&handle).await? != Some(WorkflowExecutionStatus::Completed) {
            return Ok(None);
        }
        let raw = handle
            .get_result(WorkflowGetResultOptions::default())
            .await
            .map_err(Self::to_error)?;
        let result: ResultJson = Self::from_raw(raw)?;
        Ok(Some(HarnessResult {
            summary: result.summary,
            outputs: result.outputs,
            open_questions: result.open_questions,
        }))
    }
}
