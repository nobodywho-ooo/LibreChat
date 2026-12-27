#![allow(clippy::unwrap_used)]

use std::future::Future;
use std::time::Duration;

use chat_application::{HarnessError, HarnessRunKey, HarnessRuntime, HarnessStart};
use chat_domain::{HarnessRunId, HarnessSpec, HarnessState, HarnessStatus};
use chat_infrastructure::TemporalHarnessRuntime;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use shared_domain::{ConversationId, UserId};
use temporalio_macros::{workflow, workflow_methods};
use temporalio_sdk::testing::{LocalWorkflowEnvironmentOptions, WorkflowEnvironment};
use temporalio_sdk::{
    Runtime, SyncWorkflowContext, Worker, WorkerOptions, WorkflowContext, WorkflowContextView, WorkflowResult,
};

const TASK_QUEUE: &str = "harness-hello";

#[derive(Serialize, Deserialize)]
pub struct HelloInput {
    run_id: String,
    conversation_id: String,
    user_id: String,
    project_id: Option<String>,
    inputs: Value,
}

#[derive(Serialize, Deserialize)]
pub struct HelloStatus {
    state: String,
    phase: String,
    progress: Option<u8>,
    question: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub struct HelloResult {
    summary: String,
    outputs: Vec<String>,
    open_questions: Vec<String>,
}

#[workflow]
#[derive(Default)]
pub struct HelloHarness {
    answer: Option<String>,
}

#[workflow_methods]
impl HelloHarness {
    #[run(name = "HelloHarness")]
    pub async fn run(ctx: &mut WorkflowContext<Self>, input: HelloInput) -> WorkflowResult<HelloResult> {
        ctx.wait_condition(|state| state.answer.is_some()).await?;
        let answer = ctx.state(|state| state.answer.clone().unwrap_or_default());
        let name = input.inputs["name"].as_str().unwrap_or_default().to_owned();
        Ok(HelloResult {
            summary: format!("{name} answered: {answer}"),
            outputs: vec![format!("/workspace/outputs/{}/hello.txt", input.run_id)],
            open_questions: Vec::new(),
        })
    }

    #[signal(name = "answer")]
    pub fn record_answer(&mut self, _ctx: &mut SyncWorkflowContext<Self>, text: String) {
        self.answer = Some(text);
    }

    #[query(name = "status")]
    pub fn report_status(&self, _ctx: &WorkflowContextView) -> HelloStatus {
        match self.answer {
            None => HelloStatus {
                state: "waiting_for_answer".into(),
                phase: "greeting".into(),
                progress: Some(50),
                question: Some("What should I say?".into()),
            },
            Some(_) => HelloStatus {
                state: "running".into(),
                phase: "replying".into(),
                progress: Some(90),
                question: None,
            },
        }
    }
}

fn build_spec() -> HarnessSpec {
    HarnessSpec {
        name: "hello".into(),
        description: "Greets.".into(),
        inputs: "name (string).".into(),
        workflow: "HelloHarness".into(),
        task_queue: TASK_QUEUE.into(),
    }
}

async fn wait_for<T>(mut check: impl AsyncFnMut() -> Option<T>) -> T {
    let found = async {
        loop {
            if let Some(found) = check().await {
                return found;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(30), found)
        .await
        .unwrap()
}

async fn run_with_worker(worker: &mut Worker, test: impl Future<Output = ()>) {
    tokio::select! {
        () = test => {}
        ran = worker.run() => panic!("the worker stopped: {ran:?}"),
    }
}

#[tokio::test]
async fn a_harness_run_is_started_followed_answered_and_its_result_read_through_temporal() {
    let env = WorkflowEnvironment::start_local(LocalWorkflowEnvironmentOptions::default())
        .await
        .unwrap();
    let runtime = Runtime::from_current_tokio(Default::default()).unwrap();
    let options = WorkerOptions::new(TASK_QUEUE)
        .register_workflow::<HelloHarness>()
        .unwrap()
        .build();
    let mut worker = Worker::new(&runtime, env.client().clone(), options).unwrap();
    let harness = TemporalHarnessRuntime::new(env.client().clone(), vec![build_spec()]);
    let key = HarnessRunKey {
        conversation: ConversationId::new(),
        run: HarnessRunId::new(),
    };

    run_with_worker(&mut worker, async {
        let start = |inputs: &str| HarnessStart {
            key,
            spec: build_spec(),
            inputs: inputs.to_owned(),
            user: UserId::new(),
            project: None,
        };
        assert!(matches!(
            harness.start(start("[1]")).await,
            Err(HarnessError::InvalidInputs(_))
        ));
        harness.start(start(r#"{"name": "Ada"}"#)).await.unwrap();

        let waiting = wait_for(async || {
            harness
                .find_status(key)
                .await
                .unwrap()
                .filter(|status| status.state == HarnessState::WaitingForAnswer)
        })
        .await;
        assert_eq!(
            waiting,
            HarnessStatus {
                state: HarnessState::WaitingForAnswer,
                phase: "greeting".into(),
                progress: Some(50),
                question: Some("What should I say?".into()),
                error: None,
            }
        );
        assert_eq!(harness.find_result(key).await.unwrap(), None);
        let elsewhere = HarnessRunKey {
            conversation: ConversationId::new(),
            ..key
        };
        assert_eq!(harness.find_status(elsewhere).await.unwrap(), None);
        assert!(!harness.send_answer(elsewhere, "hi").await.unwrap());

        assert!(harness.send_answer(key, "Hello, world").await.unwrap());
        let result = wait_for(async || harness.find_result(key).await.unwrap()).await;
        assert_eq!(result.summary, "Ada answered: Hello, world");
        assert_eq!(
            result.outputs,
            [format!("/workspace/outputs/{}/hello.txt", key.run)]
        );
        let done = harness.find_status(key).await.unwrap().unwrap();
        assert_eq!(done.state, HarnessState::Done);
        assert!(!harness.send_answer(key, "again").await.unwrap());
    })
    .await;
    drop(worker);
    env.shutdown().await.unwrap();
}
