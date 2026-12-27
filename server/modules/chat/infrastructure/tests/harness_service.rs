#![allow(clippy::unwrap_used)]

mod common;

use chat_application::{
    HARNESS_ANSWER_TOOL, HARNESS_RESULTS_TOOL, HARNESS_STATUS_TOOL, ModelEvent, PromptMessage,
    START_HARNESS_NAME, StartTurn,
};
use chat_domain::{
    ContentPart, HarnessEntry, HarnessOutput, HarnessRequest, HarnessResult, HarnessSpec, HarnessState,
    HarnessStatus, ToolCall, ToolCallPart, ToolOutcome, ToolOutput, ToolRequest,
};
use shared_application::Db;
use shared_domain::Actor;

use common::{
    FakeHarnessRuntime, FakeModel, build_first_message, build_turn_service_with_harness, create_project_with,
    create_user, start,
};

fn build_spec() -> HarnessSpec {
    HarnessSpec {
        name: "esg-dd".into(),
        description: "ESG due diligence of a company from its annual report.".into(),
        inputs: "company (string) and annual_report (a project file path).".into(),
        entry: HarnessEntry::parse("esg-dd/harness/main.py").unwrap(),
        guide: "Show the gate exactly as returned.".into(),
        allowed_tools: vec!["web_search".into()],
    }
}

fn call_harness(request: HarnessRequest) -> ToolCall {
    ToolCall {
        id: "call_1".into(),
        request: ToolRequest::Harness(request),
    }
}

async fn ask_in_project(db: &Db, actor: Actor, text: &str) -> StartTurn {
    let project = create_project_with(db, &[(actor, "member")]).await;
    StartTurn {
        project: Some(project),
        ..build_first_message(text)
    }
}

fn build_waiting_status() -> HarnessStatus {
    HarnessStatus {
        state: HarnessState::WaitingForAnswer,
        phase: "gate".into(),
        progress: Some(40),
        question: Some("Confirm the peer group?".into()),
        error: None,
    }
}

#[sqlx::test(migrations = "../../../migrations")]
async fn starting_a_harness_runs_it_in_this_conversation_and_tells_the_model_to_stop(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let harness = FakeHarnessRuntime::offering(vec![build_spec()]);
    let start_call = call_harness(HarnessRequest::Start {
        harness: "esg-dd".into(),
        inputs: r#"{"company": "Ørsted"}"#.into(),
    });
    let model = FakeModel::answering_rounds(vec![vec![ModelEvent::ToolCall(start_call.clone())], vec![]]);
    let turns = build_turn_service_with_harness(model.clone(), harness.clone());

    let turn = start(
        &db,
        &turns,
        alice,
        ask_in_project(&db, alice, "Run the ESG DD on Ørsted").await,
    )
    .await;
    let generated = turns.generate(&turn, |_| {}, std::future::pending()).await;
    let mut tx = db.write(alice).await.unwrap();
    let completed = turns.complete(&mut tx, generated).await.unwrap();

    let starts = harness.take_starts();
    assert_eq!(starts.len(), 1);
    assert_eq!(starts[0].key.conversation, turn.conversation_id);
    assert_eq!(starts[0].spec, build_spec());
    assert_eq!(starts[0].inputs, r#"{"company": "Ørsted"}"#);
    assert_eq!(starts[0].user, alice.user_id().unwrap());
    let run = starts[0].key.run;
    assert_eq!(
        completed.reply.content()[0],
        ContentPart::ToolCall(ToolCallPart {
            call: start_call,
            outcome: Some(ToolOutcome::Succeeded(ToolOutput::Harness(
                HarnessOutput::Started {
                    run,
                    harness: "esg-dd".into(),
                    guide: "Show the gate exactly as returned.".into(),
                }
            ))),
        })
    );
    let requests = model.take_requests();
    let names: Vec<&str> = requests[0].tools.iter().map(|tool| tool.name).collect();
    assert_eq!(
        names,
        [
            START_HARNESS_NAME,
            HARNESS_STATUS_TOOL.name,
            HARNESS_ANSWER_TOOL.name,
            HARNESS_RESULTS_TOOL.name
        ]
    );
    assert!(
        requests[0].tools[0]
            .description
            .contains("- esg-dd: ESG due diligence")
    );
    let Some(PromptMessage::ToolResult { content, .. }) = requests[1].prompt.last() else {
        panic!("the start's result goes back to the model");
    };
    assert!(content.contains(&format!("run {run}")));
    assert!(content.contains("stop"));
    assert!(content.ends_with("How to handle this harness:\nShow the gate exactly as returned."));
}

#[sqlx::test(migrations = "../../../migrations")]
async fn an_unknown_harness_or_inputs_that_are_not_an_object_start_nothing(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let harness = FakeHarnessRuntime::offering(vec![build_spec()]);
    let unknown = call_harness(HarnessRequest::Start {
        harness: "tax-return".into(),
        inputs: "{}".into(),
    });
    let not_an_object = ToolCall {
        id: "call_2".into(),
        ..call_harness(HarnessRequest::Start {
            harness: "esg-dd".into(),
            inputs: "Ørsted".into(),
        })
    };
    let model = FakeModel::answering_rounds(vec![
        vec![ModelEvent::ToolCall(unknown), ModelEvent::ToolCall(not_an_object)],
        vec![],
    ]);
    let turns = build_turn_service_with_harness(model.clone(), harness.clone());

    let turn = start(&db, &turns, alice, ask_in_project(&db, alice, "Hi").await).await;
    let generated = turns.generate(&turn, |_| {}, std::future::pending()).await;
    let mut tx = db.write(alice).await.unwrap();
    let completed = turns.complete(&mut tx, generated).await.unwrap();

    assert!(harness.take_starts().is_empty());
    let outcomes: Vec<_> = completed
        .reply
        .content()
        .iter()
        .filter_map(|part| match part {
            ContentPart::ToolCall(part) => part.outcome.clone(),
            _ => None,
        })
        .collect();
    assert_eq!(
        outcomes,
        [
            ToolOutcome::Succeeded(ToolOutput::Harness(HarnessOutput::UnknownHarness)),
            ToolOutcome::Succeeded(ToolOutput::Harness(HarnessOutput::InvalidInputs(
                "the inputs must be a JSON object".into()
            ))),
        ]
    );
    let prompt = &model.take_requests()[1].prompt;
    let PromptMessage::ToolResult { content, .. } = &prompt[prompt.len() - 2] else {
        panic!("each result goes back to the model");
    };
    assert_eq!(
        content,
        "There is no harness with that name; use one listed in start_harness."
    );
}

#[sqlx::test(migrations = "../../../migrations")]
async fn status_answer_and_results_reach_the_run_and_unfinished_runs_have_no_results(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let harness = FakeHarnessRuntime::offering(vec![build_spec()]).reporting(build_waiting_status(), None);
    let run = "0193a4d2-7b1c-7c3e-9f00-000000000001";
    let calls = [
        HarnessRequest::Status { run: run.into() },
        HarnessRequest::Answer {
            run: run.into(),
            text: "Yes, all four confirmed.".into(),
        },
        HarnessRequest::Results { run: run.into() },
        HarnessRequest::Status {
            run: "not-a-run".into(),
        },
    ];
    let model = FakeModel::answering_rounds(vec![
        calls
            .iter()
            .enumerate()
            .map(|(n, request)| {
                ModelEvent::ToolCall(ToolCall {
                    id: format!("call_{n}"),
                    request: ToolRequest::Harness(request.clone()),
                })
            })
            .collect(),
        vec![],
    ]);
    let turns = build_turn_service_with_harness(model.clone(), harness.clone());

    let turn = start(
        &db,
        &turns,
        alice,
        ask_in_project(&db, alice, "How is it going?").await,
    )
    .await;
    let generated = turns.generate(&turn, |_| {}, std::future::pending()).await;
    let mut tx = db.write(alice).await.unwrap();
    let completed = turns.complete(&mut tx, generated).await.unwrap();

    let answers = harness.take_answers();
    assert_eq!(answers.len(), 1);
    assert_eq!(answers[0].0.conversation, turn.conversation_id);
    assert_eq!(answers[0].0.run.to_string(), run);
    assert_eq!(answers[0].1, "Yes, all four confirmed.");
    let outputs: Vec<_> = completed
        .reply
        .content()
        .iter()
        .filter_map(|part| match part {
            ContentPart::ToolCall(ToolCallPart {
                outcome: Some(ToolOutcome::Succeeded(ToolOutput::Harness(output))),
                ..
            }) => Some(output.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        outputs,
        [
            HarnessOutput::Status(build_waiting_status()),
            HarnessOutput::Answered,
            HarnessOutput::NotFinished(build_waiting_status()),
            HarnessOutput::NotFound,
        ]
    );
    let prompt = &model.take_requests()[1].prompt;
    let PromptMessage::ToolResult { content, .. } = &prompt[prompt.len() - 4] else {
        panic!("each result goes back to the model");
    };
    assert!(content.contains("Question for the user"));
    assert!(content.contains("Confirm the peer group?"));
}

#[sqlx::test(migrations = "../../../migrations")]
async fn a_finished_run_reports_its_summary_files_and_open_questions(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let done = HarnessStatus {
        state: HarnessState::Done,
        phase: String::new(),
        progress: None,
        question: None,
        error: None,
    };
    let result = HarnessResult {
        summary: "Two material topics.".into(),
        outputs: vec!["/workspace/outputs/report.docx".into()],
        open_questions: vec!["Why did Scope 3 drop?".into()],
    };
    let harness = FakeHarnessRuntime::offering(vec![build_spec()]).reporting(done, Some(result.clone()));
    let model = FakeModel::answering_rounds(vec![
        vec![ModelEvent::ToolCall(call_harness(HarnessRequest::Results {
            run: "0193a4d2-7b1c-7c3e-9f00-000000000001".into(),
        }))],
        vec![],
    ]);
    let turns = build_turn_service_with_harness(model.clone(), harness);

    let turn = start(&db, &turns, alice, ask_in_project(&db, alice, "Results?").await).await;
    turns.generate(&turn, |_| {}, std::future::pending()).await;

    let Some(PromptMessage::ToolResult { content, .. }) = model.take_requests()[1].prompt.last().cloned()
    else {
        panic!("the results go back to the model");
    };
    assert_eq!(
        content,
        "Summary:\nTwo material topics.\n\nOutput files:\n- /workspace/outputs/report.docx\n\n\
         Open questions:\n- Why did Scope 3 drop?"
    );
}
