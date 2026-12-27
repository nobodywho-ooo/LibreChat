#![allow(clippy::unwrap_used)]

mod common;

use chat_application::{
    Delta, HarnessCompletion, HarnessToolService, ModelEvent, PromptMessage, RunHarnessToolError, Toolbox,
};
use chat_domain::{
    ConversationId, HarnessRequest, HarnessRun, HarnessRunId, RunBashRequest, SubagentRequest, ToolCall,
    ToolOutcome, ToolOutput, ToolRequest, WebSearchRequest,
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

    let result = service.run_tool(&run, &run_bash("echo 42")).await.unwrap();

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

    let bash = service.run_tool(&run, &run_bash("ls")).await;
    let harness = service.run_tool(&run, &nested).await;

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

fn spawn_subagent(task: &str) -> ToolRequest {
    ToolRequest::SpawnSubagent(SubagentRequest { task: task.into() })
}

fn call(id: &str, request: ToolRequest) -> ToolCall {
    ToolCall {
        id: id.into(),
        request,
    }
}

#[tokio::test]
async fn a_subagent_works_with_the_runs_tools_and_anything_else_is_refused_and_recorded() {
    let model = FakeModel::answering_rounds(vec![
        vec![
            ModelEvent::ToolCall(call("sub_1", run_bash("ls"))),
            ModelEvent::ToolCall(call(
                "sub_2",
                ToolRequest::WebSearch(WebSearchRequest { query: "x".into() }),
            )),
        ],
        vec![ModelEvent::Delta(Delta::Text("There are 3 files.".into()))],
    ]);
    let sandbox = FakeSandbox::printing("a\nb\nc\n");
    let service = build_service(model.clone(), sandbox.clone());
    let project = ProjectId::new();
    let run = start_run(project, &["spawn_subagent", "run_bash"]);

    let result = service
        .run_tool(&run, &spawn_subagent("Count the files."))
        .await
        .unwrap();

    assert!(matches!(
        result.outcome,
        ToolOutcome::Succeeded(ToolOutput::Subagent(_))
    ));
    assert_eq!(result.text, "There are 3 files.");
    assert_eq!(sandbox.take_runs(), [(project, "ls".to_owned())]);
    let names: Vec<&str> = result.calls.iter().map(|recorded| recorded.name).collect();
    assert_eq!(names, ["run_bash", "web_search", "spawn_subagent"]);
    assert_eq!(result.calls[1].text, "web_search is not available to you.");
    let offered: Vec<&str> = model.take_requests()[0]
        .tools
        .iter()
        .map(|tool| tool.name)
        .collect();
    assert_eq!(offered, ["run_bash"]);
}

#[tokio::test]
async fn a_subagent_needs_spawn_subagent_and_cannot_spawn_one_itself() {
    let model = FakeModel::answering_rounds(vec![
        vec![ModelEvent::ToolCall(call("sub_1", spawn_subagent("Go deeper.")))],
        vec![ModelEvent::Delta(Delta::Text("Done.".into()))],
    ]);
    let service = build_service(model.clone(), FakeSandbox::printing(""));
    let project = ProjectId::new();

    let refused = service
        .run_tool(&start_run(project, &["run_bash"]), &spawn_subagent("x"))
        .await;
    let result = service
        .run_tool(&start_run(project, &["spawn_subagent"]), &spawn_subagent("x"))
        .await
        .unwrap();

    assert!(matches!(refused, Err(RunHarnessToolError::NotAllowed(name)) if name == "spawn_subagent"));
    assert_eq!(result.text, "Done.");
    assert!(matches!(result.calls[0].outcome, ToolOutcome::Failed));
    assert!(model.take_requests()[0].tools.is_empty());
}
