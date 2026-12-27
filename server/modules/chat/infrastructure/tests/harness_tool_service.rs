#![allow(clippy::unwrap_used)]

mod common;

use chat_application::{HarnessCompletion, HarnessToolService, PromptMessage, RunHarnessToolError, Toolbox};
use chat_domain::{
    ConversationId, HarnessRequest, HarnessRun, HarnessRunId, RunBashRequest, ToolOutcome, ToolOutput,
    ToolRequest,
};
use shared_domain::{ProjectId, UserId};

use common::{FakeModel, FakeSandbox, TestTurnPorts};

fn start_run(project: ProjectId, allowed: &[&str]) -> HarnessRun {
    HarnessRun::start(
        HarnessRunId::new(),
        ConversationId::new(),
        project,
        UserId::new(),
        "hello".into(),
        "{}".into(),
        allowed.iter().map(|tool| (*tool).to_owned()).collect(),
    )
}

fn build_service(model: FakeModel, sandbox: FakeSandbox) -> HarnessToolService<TestTurnPorts> {
    let toolbox = Toolbox::new(model.clone(), None, Some(sandbox), None, None);
    HarnessToolService::new(model, toolbox)
}

fn run_bash(command: &str) -> ToolRequest {
    ToolRequest::RunBash(RunBashRequest {
        command: command.into(),
    })
}

#[tokio::test]
async fn an_allowed_tool_runs_in_the_runs_project_and_returns_what_the_model_would_see() {
    let sandbox = FakeSandbox::printing("42\n");
    let service = build_service(FakeModel::replying(Vec::new()), sandbox.clone());
    let project = ProjectId::new();
    let run = start_run(project, &["run_bash"]);

    let result = service
        .run_tool(&run, "run_bash", &run_bash("echo 42"))
        .await
        .unwrap();

    assert_eq!(sandbox.take_runs(), [(project, "echo 42".to_owned())]);
    assert!(matches!(
        result.outcome,
        ToolOutcome::Succeeded(ToolOutput::RunBash(_))
    ));
    assert!(result.text.contains("42"));
}

#[tokio::test]
async fn tools_outside_the_skills_list_and_delegation_are_refused() {
    let sandbox = FakeSandbox::printing("");
    let service = build_service(FakeModel::replying(Vec::new()), sandbox.clone());
    let run = start_run(ProjectId::new(), &["start_harness"]);
    let nested = ToolRequest::Harness(HarnessRequest::Start {
        harness: "hello".into(),
        inputs: "{}".into(),
    });

    let bash = service.run_tool(&run, "run_bash", &run_bash("ls")).await;
    let harness = service.run_tool(&run, "start_harness", &nested).await;

    assert!(matches!(bash, Err(RunHarnessToolError::NotAllowed(name)) if name == "run_bash"));
    assert!(matches!(harness, Err(RunHarnessToolError::NotAllowed(_))));
    assert!(sandbox.take_runs().is_empty());
}

#[tokio::test]
async fn a_completion_sends_the_system_prompt_and_schema_to_the_model() {
    let model = FakeModel::replying(Vec::new());
    let service = build_service(model.clone(), FakeSandbox::printing(""));

    let answer = service
        .complete(HarnessCompletion {
            system: Some("Be brief.".into()),
            prompt: "Greet Ada.".into(),
            schema: Some(r#"{"type": "object"}"#.into()),
        })
        .await
        .unwrap();

    assert_eq!(answer, r#"{"greeting": "Hello"}"#);
    assert_eq!(
        model.take_generations(),
        [(
            vec![
                PromptMessage::System("Be brief.".into()),
                PromptMessage::User("Greet Ada.".into()),
            ],
            Some(r#"{"type": "object"}"#.to_owned()),
        )]
    );
}
