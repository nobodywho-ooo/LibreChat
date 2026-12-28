#![allow(clippy::unwrap_used)]

mod common;

use chat_application::{
    ConversationRepository, Delta, DriveDownload, ModelEvent, ONEDRIVE_IMPORT_TOOL, ONEDRIVE_LIST_TOOL,
    ONEDRIVE_SEARCH_TOOL, PromptMessage, RUN_BASH_TOOL, SPAWN_SUBAGENT_TOOL, StartTurn, StartTurnError,
    StartedTurn, TurnEvent, WEB_SEARCH_TOOL,
};
use chat_domain::{
    Author, CodeRun, ContentPart, DriveItem, DriveListing, DriveUnavailable, MessageId, MessageStatus,
    MessageText, OneDriveOutput, OneDriveRequest, RunBashRequest, SubagentRequest, Title, Tool, ToolCall,
    ToolCallPart, ToolOutcome, ToolOutput, ToolRequest, WebSearchRequest, WebSource,
};
use chat_infrastructure::PgConversationRepository;
use shared_application::Db;
use shared_domain::{Actor, ProjectId};

use common::{
    FakeModel, FakeOneDrive, FakeSandbox, FakeWebSearch, Turns, build_first_message, build_turn_service,
    build_turn_service_with_onedrive, build_turn_service_with_sandbox, build_turn_service_with_search,
    create_project_with, create_user, link_conversation, start, unlink_conversation,
};

fn ask_with_search(text: &str) -> StartTurn {
    StartTurn {
        tools: vec![Tool::WebSearch],
        ..build_first_message(text)
    }
}

fn search_for(id: &str, query: &str) -> ToolCall {
    ToolCall {
        id: id.into(),
        request: ToolRequest::WebSearch(WebSearchRequest { query: query.into() }),
    }
}

fn build_source() -> WebSource {
    WebSource {
        title: "Prague".into(),
        url: "https://example.com/prague".into(),
        snippet: "Capital of Czechia".into(),
        highlights: vec!["It has a castle.".into()],
        published: None,
    }
}

fn label_event(event: TurnEvent<'_>) -> (&'static str, usize) {
    match event {
        TurnEvent::Delta { part, .. } => ("delta", part.0),
        TurnEvent::ToolCallStarted { part, .. } => ("started", part.0),
        TurnEvent::ToolCallFinished { part, .. } => ("finished", part.0),
    }
}

#[sqlx::test(migrations = "../../../migrations")]
async fn a_first_message_starts_a_conversation_and_the_reply_and_title_are_stored(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let turns = build_turn_service(FakeModel::replying(vec![
        Delta::Think("Hmm. ".into()),
        Delta::Think("Easy.".into()),
        Delta::Text("Hel".into()),
        Delta::Text("lo!".into()),
    ]));

    let turn = start(&db, &turns, alice, build_first_message("Hi there")).await;
    let mut streamed = Vec::new();
    let generated = turns
        .generate(
            &turn,
            |event| {
                if let TurnEvent::Delta { part, .. } = event {
                    streamed.push(part.0);
                }
            },
            std::future::pending(),
        )
        .await;
    let mut tx = db.write(alice).await.unwrap();
    let completed = turns.complete(&mut tx, generated).await.unwrap();
    tx.commit(()).await.unwrap().into_inner();

    assert_eq!(streamed, [0, 0, 1, 1]);
    assert_eq!(completed.reply.status(), MessageStatus::Complete);
    assert_eq!(
        completed.reply.content(),
        [
            ContentPart::Think("Hmm. Easy.".into()),
            ContentPart::Text("Hello!".into())
        ]
    );
    assert_eq!(completed.reply.parent_id(), Some(turn.user_message.id()));
    assert_eq!(completed.reply.author(), &Author::Model);
    assert_eq!(completed.new_title, Some(Title::parse("A fine title").unwrap()));
    assert_eq!(completed.conversation.title.as_deref(), Some("A fine title"));
}

#[sqlx::test(migrations = "../../../migrations")]
async fn a_rename_during_generation_is_not_overwritten_by_the_generated_title(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let turns = build_turn_service(FakeModel::replying(vec![Delta::Text("Hi".into())]));
    let turn = start(&db, &turns, alice, build_first_message("Hi")).await;
    let generated = turns.generate(&turn, |_| {}, std::future::pending()).await;

    let mut tx = db.write(alice).await.unwrap();
    common::build_conversation_service()
        .rename(&mut tx, turn.conversation_id, Title::parse("Mine").unwrap())
        .await
        .unwrap();
    let completed = turns.complete(&mut tx, generated).await.unwrap();

    assert_eq!(completed.new_title, None);
    assert_eq!(completed.conversation.title.as_deref(), Some("Mine"));
}

#[sqlx::test(migrations = "../../../migrations")]
async fn a_cancelled_reply_is_stored_unfinished_with_what_arrived(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let turns = build_turn_service(FakeModel::hanging_after(vec![Delta::Text("Half".into())]));
    let turn = start(&db, &turns, alice, build_first_message("Hi")).await;

    let (cancel, cancelled) = tokio::sync::oneshot::channel::<()>();
    let generate = turns.generate(&turn, |_| {}, async {
        let _ = cancelled.await;
    });
    tokio::pin!(generate);
    tokio::select! {
        _ = &mut generate => panic!("the fake model never finishes"),
        () = tokio::time::sleep(std::time::Duration::from_millis(50)) => {}
    }
    cancel.send(()).unwrap();
    let generated = generate.await;

    let mut tx = db.write(alice).await.unwrap();
    let completed = turns.complete(&mut tx, generated).await.unwrap();
    assert_eq!(completed.reply.status(), MessageStatus::Unfinished);
    assert_eq!(completed.reply.extract_text(), "Half");
}

#[sqlx::test(migrations = "../../../migrations")]
async fn an_unavailable_model_gives_an_error_reply(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let turns = build_turn_service(FakeModel::failing());
    let turn = start(&db, &turns, alice, build_first_message("Hi")).await;

    let generated = turns.generate(&turn, |_| {}, std::future::pending()).await;
    let mut tx = db.write(alice).await.unwrap();
    let completed = turns.complete(&mut tx, generated).await.unwrap();

    assert_eq!(completed.reply.status(), MessageStatus::Error);
    assert!(matches!(completed.reply.content(), [ContentPart::Error(_)]));
    assert_eq!(completed.conversation.title, None);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn a_follow_up_sees_the_branch_it_answers(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let turns = build_turn_service(FakeModel::replying(vec![Delta::Text("Hi".into())]));
    let first = start(&db, &turns, alice, build_first_message("Hi")).await;
    let generated = turns.generate(&first, |_| {}, std::future::pending()).await;
    let mut tx = db.write(alice).await.unwrap();
    let completed = turns.complete(&mut tx, generated).await.unwrap();
    tx.commit(()).await.unwrap().into_inner();

    let follow_up = start(
        &db,
        &turns,
        alice,
        StartTurn {
            conversation_id: Some(first.conversation_id),
            message_id: MessageId::new(),
            parent_id: Some(completed.reply.id()),
            text: MessageText::parse("And again").unwrap(),
            tools: Vec::new(),
            project: None,
        },
    )
    .await;

    assert_eq!(follow_up.conversation_id, first.conversation_id);
    assert_eq!(follow_up.user_message.parent_id(), Some(completed.reply.id()));
}

#[sqlx::test(migrations = "../../../migrations")]
async fn posting_needs_a_known_parent_a_fresh_id_and_membership(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let mallory = create_user(&db).await;
    let turns = build_turn_service(FakeModel::replying(Vec::new()));
    let first = start(&db, &turns, alice, build_first_message("Hi")).await;

    let follow_up = |id, parent| StartTurn {
        conversation_id: Some(first.conversation_id),
        message_id: id,
        parent_id: parent,
        text: MessageText::parse("More").unwrap(),
        tools: Vec::new(),
        project: None,
    };
    let mut tx = db.write(alice).await.unwrap();

    let unknown_parent = turns
        .start(&mut tx, follow_up(MessageId::new(), Some(MessageId::new())))
        .await;
    assert!(matches!(unknown_parent, Err(StartTurnError::ParentNotFound)));

    let reused_id = turns
        .start(
            &mut tx,
            follow_up(first.user_message.id(), Some(first.user_message.id())),
        )
        .await;
    assert!(matches!(reused_id, Err(StartTurnError::AlreadyStarted)));
    drop(tx);

    let mut tx = db.write(mallory).await.unwrap();
    let stranger = turns
        .start(
            &mut tx,
            follow_up(MessageId::new(), Some(first.user_message.id())),
        )
        .await;
    assert!(matches!(stranger, Err(StartTurnError::NotFound)));
}

#[sqlx::test(migrations = "../../../migrations")]
async fn a_web_search_feeds_its_sources_back_to_the_model_and_the_reply_keeps_the_call(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let model = FakeModel::answering_rounds(vec![
        vec![
            ModelEvent::Delta(Delta::Text("Let me look.".into())),
            ModelEvent::ToolCall(search_for("call_1", "prague castle")),
        ],
        vec![ModelEvent::Delta(Delta::Text("It is in Prague [1].".into()))],
    ]);
    let search = FakeWebSearch::finding(vec![build_source()]);
    let turns = build_turn_service_with_search(model.clone(), search.clone());
    let turn = start(&db, &turns, alice, ask_with_search("Where is the castle?")).await;

    let mut events = Vec::new();
    let generated = turns
        .generate(
            &turn,
            |event| events.push(label_event(event)),
            std::future::pending(),
        )
        .await;
    let mut tx = db.write(alice).await.unwrap();
    let completed = turns.complete(&mut tx, generated).await.unwrap();

    assert_eq!(completed.reply.status(), MessageStatus::Complete);
    assert_eq!(
        completed.reply.content(),
        [
            ContentPart::Text("Let me look.".into()),
            ContentPart::ToolCall(ToolCallPart {
                call: search_for("call_1", "prague castle"),
                outcome: Some(ToolOutcome::Succeeded(ToolOutput::WebSearch(
                    vec![build_source()]
                ))),
            }),
            ContentPart::Text("It is in Prague [1].".into()),
        ]
    );
    assert_eq!(
        events,
        [("delta", 0), ("started", 1), ("finished", 1), ("delta", 2)]
    );
    assert_eq!(search.take_queries(), ["prague castle"]);

    let requests = model.take_requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].tools, [WEB_SEARCH_TOOL]);
    assert_eq!(
        requests[1].prompt[2..],
        [
            PromptMessage::Assistant {
                text: "Let me look.".into(),
                tool_calls: vec![search_for("call_1", "prague castle")],
            },
            PromptMessage::ToolResult {
                call_id: "call_1".into(),
                content: concat!(
                    "# Search 0: \"Prague\"\n",
                    "Anchor: \\ue202turn0search0\n",
                    "URL: https://example.com/prague\n",
                    "Summary: Capital of Czechia\n",
                    "\n## Highlights\n\nIt has a castle.",
                )
                .into(),
            },
        ]
    );
}

#[sqlx::test(migrations = "../../../migrations")]
async fn tool_calls_from_one_reply_all_run_and_all_results_go_back(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let model = FakeModel::answering_rounds(vec![
        vec![
            ModelEvent::ToolCall(search_for("call_1", "prague")),
            ModelEvent::ToolCall(search_for("call_2", "brno")),
        ],
        vec![ModelEvent::Delta(Delta::Text("Both are cities.".into()))],
    ]);
    let search = FakeWebSearch::finding(vec![build_source()]);
    let turns = build_turn_service_with_search(model.clone(), search.clone());
    let turn = start(&db, &turns, alice, ask_with_search("Prague and Brno?")).await;

    let generated = turns.generate(&turn, |_| {}, std::future::pending()).await;
    let mut tx = db.write(alice).await.unwrap();
    let completed = turns.complete(&mut tx, generated).await.unwrap();

    assert_eq!(search.take_queries(), ["prague", "brno"]);
    assert!(matches!(
        completed.reply.content(),
        [
            ContentPart::ToolCall(_),
            ContentPart::ToolCall(_),
            ContentPart::Text(_)
        ]
    ));
    let results: Vec<(String, String)> = model.take_requests()[1]
        .prompt
        .iter()
        .filter_map(|message| match message {
            PromptMessage::ToolResult { call_id, content } => Some((call_id.clone(), content.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(results.len(), 2);
    assert_eq!(results[0].0, "call_1");
    assert!(results[0].1.contains("\\ue202turn0search0"));
    assert_eq!(results[1].0, "call_2");
    assert!(results[1].1.contains("\\ue202turn1search0"));
}

#[sqlx::test(migrations = "../../../migrations")]
async fn a_failed_search_is_told_to_the_model_and_the_turn_still_completes(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let model = FakeModel::answering_rounds(vec![
        vec![ModelEvent::ToolCall(search_for("call_1", "prague"))],
        vec![ModelEvent::Delta(Delta::Text("I could not search.".into()))],
    ]);
    let turns = build_turn_service_with_search(model.clone(), FakeWebSearch::failing());
    let turn = start(&db, &turns, alice, ask_with_search("Prague?")).await;

    let generated = turns.generate(&turn, |_| {}, std::future::pending()).await;
    let mut tx = db.write(alice).await.unwrap();
    let completed = turns.complete(&mut tx, generated).await.unwrap();

    assert_eq!(completed.reply.status(), MessageStatus::Complete);
    assert_eq!(
        completed.reply.content()[0],
        ContentPart::ToolCall(ToolCallPart {
            call: search_for("call_1", "prague"),
            outcome: Some(ToolOutcome::Failed),
        })
    );
    assert_eq!(
        model.take_requests()[1].prompt.last(),
        Some(&PromptMessage::ToolResult {
            call_id: "call_1".into(),
            content: "The tool call failed.".into(),
        })
    );
}

#[sqlx::test(migrations = "../../../migrations")]
async fn web_search_is_not_offered_when_it_is_not_configured(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let model = FakeModel::replying(vec![Delta::Text("Hi".into())]);
    let turns = build_turn_service(model.clone());
    let turn = start(&db, &turns, alice, ask_with_search("Prague?")).await;

    turns.generate(&turn, |_| {}, std::future::pending()).await;

    assert_eq!(model.take_requests()[0].tools, []);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn a_reply_cancelled_during_a_search_keeps_the_call_without_an_outcome(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let model = FakeModel::answering_rounds(vec![vec![ModelEvent::ToolCall(search_for("call_1", "prague"))]]);
    let turns = build_turn_service_with_search(model, FakeWebSearch::hanging());
    let turn = start(&db, &turns, alice, ask_with_search("Prague?")).await;

    let (cancel, cancelled) = tokio::sync::oneshot::channel::<()>();
    let generate = turns.generate(&turn, |_| {}, async {
        let _ = cancelled.await;
    });
    tokio::pin!(generate);
    tokio::select! {
        _ = &mut generate => panic!("the fake search never finishes"),
        () = tokio::time::sleep(std::time::Duration::from_millis(50)) => {}
    }
    cancel.send(()).unwrap();
    let generated = generate.await;

    let mut tx = db.write(alice).await.unwrap();
    let completed = turns.complete(&mut tx, generated).await.unwrap();
    assert_eq!(completed.reply.status(), MessageStatus::Unfinished);
    assert_eq!(
        completed.reply.content(),
        [ContentPart::ToolCall(ToolCallPart {
            call: search_for("call_1", "prague"),
            outcome: None,
        })]
    );
}

fn run_bash(id: &str, command: &str) -> ToolCall {
    ToolCall {
        id: id.into(),
        request: ToolRequest::RunBash(RunBashRequest {
            command: command.into(),
        }),
    }
}

fn ask_with_code(conversation: &chat_domain::Message, text: &str) -> StartTurn {
    StartTurn {
        conversation_id: Some(conversation.conversation_id()),
        message_id: MessageId::new(),
        parent_id: Some(conversation.id()),
        text: MessageText::parse(text).unwrap(),
        tools: vec![Tool::RunCode],
        project: None,
    }
}

#[sqlx::test(migrations = "../../../migrations")]
async fn bash_runs_in_the_projects_sandbox_and_its_output_goes_back(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let model = FakeModel::answering_rounds(vec![
        vec![ModelEvent::ToolCall(run_bash("call_1", "echo $((6 * 7))"))],
        vec![ModelEvent::Delta(Delta::Text("It is 42.".into()))],
    ]);
    let sandbox = FakeSandbox::printing("42\n");
    let turns = build_turn_service_with_sandbox(model.clone(), sandbox.clone());
    let first = start(&db, &turns, alice, build_first_message("Hi")).await;
    let project = ProjectId::new();
    link_conversation(&db, project, first.conversation_id).await;

    let turn = start(
        &db,
        &turns,
        alice,
        ask_with_code(&first.user_message, "What is 6 * 7?"),
    )
    .await;
    let generated = turns.generate(&turn, |_| {}, std::future::pending()).await;
    let mut tx = db.write(alice).await.unwrap();
    let completed = turns.complete(&mut tx, generated).await.unwrap();

    assert_eq!(sandbox.take_runs(), [(project, "echo $((6 * 7))".to_owned())]);
    assert_eq!(
        completed.reply.content(),
        [
            ContentPart::ToolCall(ToolCallPart {
                call: run_bash("call_1", "echo $((6 * 7))"),
                outcome: Some(ToolOutcome::Succeeded(ToolOutput::RunBash(
                    chat_domain::CodeRun {
                        stdout: "42\n".into(),
                        stderr: String::new(),
                        exit_code: Some(0),
                        timed_out: false,
                    }
                ))),
            }),
            ContentPart::Text("It is 42.".into()),
        ]
    );
    let requests = model.take_requests();
    assert_eq!(requests[0].tools, [RUN_BASH_TOOL]);
    assert_eq!(
        requests[1].prompt.last(),
        Some(&PromptMessage::ToolResult {
            call_id: "call_1".into(),
            content: "Exit code: 0\n\n## Standard output\n\n42\n\n\n## Standard error\n\n".into(),
        })
    );
}

#[sqlx::test(migrations = "../../../migrations")]
async fn a_first_message_in_a_project_starts_a_project_conversation_with_bash(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let gina = create_user(&db).await;
    let stranger = create_user(&db).await;
    let project = create_project_with(&db, &[(alice, "member"), (gina, "guest")]).await;
    let model = FakeModel::replying(Vec::new());
    let turns = build_turn_service_with_sandbox(model.clone(), FakeSandbox::printing(""));
    let in_project = || StartTurn {
        tools: vec![Tool::RunCode],
        project: Some(project),
        ..build_first_message("Hi")
    };

    let turn = start(&db, &turns, alice, in_project()).await;
    turns.generate(&turn, |_| {}, std::future::pending()).await;
    let request = model.take_requests().remove(0);
    assert_eq!(request.tools, [RUN_BASH_TOOL]);
    let Some(PromptMessage::System(brief)) = request.prompt.first() else {
        panic!("a project conversation starts with the project's brief");
    };
    assert!(brief.contains(&format!("project \"{project}\"")));
    assert!(brief.contains("/workspace"));
    let mut tx = db.read(alice).await.unwrap();
    let linked = PgConversationRepository
        .find_project(&mut tx, turn.conversation_id)
        .await
        .unwrap();
    drop(tx);
    assert_eq!(linked, Some(project));

    let mut tx = db.write(gina).await.unwrap();
    let guest = turns.start(&mut tx, in_project()).await;
    assert!(matches!(guest, Err(StartTurnError::Forbidden)));
    drop(tx);
    let mut tx = db.write(stranger).await.unwrap();
    let outsider = turns.start(&mut tx, in_project()).await;
    assert!(matches!(outsider, Err(StartTurnError::ProjectNotFound)));
    drop(tx);

    let elsewhere = start(&db, &turns, alice, build_first_message("Elsewhere")).await;
    let mut tx = db.read(alice).await.unwrap();
    let its_project = PgConversationRepository
        .find_project(&mut tx, elsewhere.conversation_id)
        .await
        .unwrap();
    drop(tx);
    let follow_up = StartTurn {
        conversation_id: Some(elsewhere.conversation_id),
        parent_id: Some(elsewhere.user_message.id()),
        project: Some(project),
        ..build_first_message("Still elsewhere")
    };
    start(&db, &turns, alice, follow_up).await;
    let mut tx = db.read(alice).await.unwrap();
    let kept = PgConversationRepository
        .find_project(&mut tx, elsewhere.conversation_id)
        .await
        .unwrap();
    assert_eq!(
        kept, its_project,
        "a follow-up does not move the chat to another project"
    );
    assert_ne!(kept, Some(project));
}

fn import_from_onedrive(id: &str, file: &str) -> ToolCall {
    ToolCall {
        id: id.into(),
        request: ToolRequest::OneDrive(OneDriveRequest::Import {
            file: file.into(),
            path: None,
        }),
    }
}

fn list_onedrive(id: &str) -> ToolCall {
    ToolCall {
        id: id.into(),
        request: ToolRequest::OneDrive(OneDriveRequest::List { folder: None }),
    }
}

fn build_report_drive() -> FakeOneDrive {
    FakeOneDrive::serving(
        DriveListing {
            items: vec![DriveItem {
                id: "drive:item".into(),
                name: "report.pdf".into(),
                location: Some("/Documents".into()),
                is_folder: false,
                size: Some(1200),
                modified_at: None,
            }],
            truncated: false,
        },
        DriveDownload {
            name: "report.pdf".into(),
            url: "https://download.example/report?token=it's".into(),
        },
    )
}

#[sqlx::test(migrations = "../../../migrations")]
async fn onedrive_imports_download_into_the_projects_sandbox_for_the_asking_user(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let model = FakeModel::answering_rounds(vec![
        vec![ModelEvent::ToolCall(import_from_onedrive("call_1", "drive:item"))],
        vec![ModelEvent::Delta(Delta::Text("Imported.".into()))],
    ]);
    let sandbox = FakeSandbox::printing("/workspace/report.pdf\n");
    let onedrive = build_report_drive();
    let turns = build_turn_service_with_onedrive(model.clone(), sandbox.clone(), onedrive.clone());
    let first = start(&db, &turns, alice, build_first_message("Hi")).await;
    let project = ProjectId::new();
    link_conversation(&db, project, first.conversation_id).await;

    let turn = start(
        &db,
        &turns,
        alice,
        ask_with_code(&first.user_message, "Get the report"),
    )
    .await;
    let generated = turns.generate(&turn, |_| {}, std::future::pending()).await;
    let mut tx = db.write(alice).await.unwrap();
    let completed = turns.complete(&mut tx, generated).await.unwrap();

    assert_eq!(onedrive.take_users(), [alice.user_id().unwrap()]);
    let runs = sandbox.take_runs();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].0, project);
    assert!(runs[0].1.contains("target='report.pdf'"));
    assert!(
        runs[0]
            .1
            .contains("'https://download.example/report?token=it'\\''s'")
    );
    assert_eq!(
        completed.reply.content()[0],
        ContentPart::ToolCall(ToolCallPart {
            call: import_from_onedrive("call_1", "drive:item"),
            outcome: Some(ToolOutcome::Succeeded(ToolOutput::OneDrive(
                OneDriveOutput::Imported {
                    name: "report.pdf".into(),
                    run: CodeRun {
                        stdout: "/workspace/report.pdf\n".into(),
                        stderr: String::new(),
                        exit_code: Some(0),
                        timed_out: false,
                    },
                }
            ))),
        })
    );
    let requests = model.take_requests();
    assert_eq!(
        requests[0].tools,
        [
            RUN_BASH_TOOL,
            ONEDRIVE_SEARCH_TOOL,
            ONEDRIVE_LIST_TOOL,
            ONEDRIVE_IMPORT_TOOL,
            SPAWN_SUBAGENT_TOOL
        ]
    );
    assert_eq!(
        requests[1].prompt.last(),
        Some(&PromptMessage::ToolResult {
            call_id: "call_1".into(),
            content: "Saved report.pdf as /workspace/report.pdf.".into(),
        })
    );
}

#[sqlx::test(migrations = "../../../migrations")]
async fn onedrive_listings_name_each_items_id(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let model = FakeModel::answering_rounds(vec![
        vec![ModelEvent::ToolCall(list_onedrive("call_1"))],
        vec![ModelEvent::Delta(Delta::Text("One file.".into()))],
    ]);
    let turns =
        build_turn_service_with_onedrive(model.clone(), FakeSandbox::printing(""), build_report_drive());
    let first = start(&db, &turns, alice, build_first_message("Hi")).await;
    link_conversation(&db, ProjectId::new(), first.conversation_id).await;

    let turn = start(
        &db,
        &turns,
        alice,
        ask_with_code(&first.user_message, "What is there?"),
    )
    .await;
    turns.generate(&turn, |_| {}, std::future::pending()).await;

    assert_eq!(
        model.take_requests()[1].prompt.last(),
        Some(&PromptMessage::ToolResult {
            call_id: "call_1".into(),
            content: "- File \"report.pdf\" (id: drive:item), in /Documents, 1200 bytes".into(),
        })
    );
}

#[sqlx::test(migrations = "../../../migrations")]
async fn onedrive_is_not_offered_to_users_who_have_not_connected_microsoft(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let model = FakeModel::answering_rounds(vec![vec![ModelEvent::Delta(Delta::Text("Hi.".into()))]]);
    let turns = build_turn_service_with_onedrive(
        model.clone(),
        FakeSandbox::printing(""),
        FakeOneDrive::unavailable(DriveUnavailable::NotConnected),
    );
    let first = start(&db, &turns, alice, build_first_message("Hi")).await;
    link_conversation(&db, ProjectId::new(), first.conversation_id).await;

    let turn = start(
        &db,
        &turns,
        alice,
        ask_with_code(&first.user_message, "What is there?"),
    )
    .await;
    turns.generate(&turn, |_| {}, std::future::pending()).await;

    let requests = model.take_requests();
    assert_eq!(requests[0].tools, [RUN_BASH_TOOL, SPAWN_SUBAGENT_TOOL]);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn onedrive_tells_the_model_when_access_has_not_been_granted(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let model = FakeModel::answering_rounds(vec![
        vec![ModelEvent::ToolCall(list_onedrive("call_1"))],
        vec![ModelEvent::Delta(Delta::Text("Not granted.".into()))],
    ]);
    let turns = build_turn_service_with_onedrive(
        model.clone(),
        FakeSandbox::printing(""),
        FakeOneDrive::unavailable(DriveUnavailable::ConsentMissing),
    );
    let first = start(&db, &turns, alice, build_first_message("Hi")).await;
    link_conversation(&db, ProjectId::new(), first.conversation_id).await;

    let turn = start(
        &db,
        &turns,
        alice,
        ask_with_code(&first.user_message, "What is there?"),
    )
    .await;
    turns.generate(&turn, |_| {}, std::future::pending()).await;

    let requests = model.take_requests();
    let Some(PromptMessage::ToolResult { content, .. }) = requests[1].prompt.last() else {
        panic!("no tool result");
    };
    assert!(content.starts_with("OneDrive access has not been granted"));
}

fn spawn_subagent(id: &str, task: &str) -> ToolCall {
    ToolCall {
        id: id.into(),
        request: ToolRequest::SpawnSubagent(SubagentRequest { task: task.into() }),
    }
}

async fn start_in_project_with_code(
    db: &Db,
    turns: &Turns,
    alice: Actor,
    text: &str,
) -> (StartedTurn, ProjectId) {
    let first = start(db, turns, alice, build_first_message("Hi")).await;
    let project = ProjectId::new();
    link_conversation(db, project, first.conversation_id).await;
    let turn = start(db, turns, alice, ask_with_code(&first.user_message, text)).await;
    (turn, project)
}

#[sqlx::test(migrations = "../../../migrations")]
async fn a_subagent_works_on_its_task_with_the_other_tools_and_its_answer_goes_back(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let model = FakeModel::answering_rounds(vec![
        vec![ModelEvent::ToolCall(spawn_subagent(
            "call_1",
            "Count the project's files.",
        ))],
        vec![ModelEvent::ToolCall(run_bash("sub_1", "ls | wc -l"))],
        vec![
            ModelEvent::Delta(Delta::Think("Easy.".into())),
            ModelEvent::Delta(Delta::Text("There are 3 files.".into())),
        ],
        vec![ModelEvent::Delta(Delta::Text("The project has 3 files.".into()))],
    ]);
    let sandbox = FakeSandbox::printing("3\n");
    let turns = build_turn_service_with_onedrive(model.clone(), sandbox.clone(), build_report_drive());

    let (turn, project) = start_in_project_with_code(&db, &turns, alice, "How many files are there?").await;
    let generated = turns.generate(&turn, |_| {}, std::future::pending()).await;
    let mut tx = db.write(alice).await.unwrap();
    let completed = turns.complete(&mut tx, generated).await.unwrap();

    assert_eq!(sandbox.take_runs(), [(project, "ls | wc -l".to_owned())]);
    assert_eq!(
        completed.reply.content(),
        [
            ContentPart::ToolCall(ToolCallPart {
                call: spawn_subagent("call_1", "Count the project's files."),
                outcome: Some(ToolOutcome::Succeeded(ToolOutput::Subagent(
                    "There are 3 files.".into()
                ))),
            }),
            ContentPart::Text("The project has 3 files.".into()),
        ]
    );
    let drive_tools = [
        RUN_BASH_TOOL,
        ONEDRIVE_SEARCH_TOOL,
        ONEDRIVE_LIST_TOOL,
        ONEDRIVE_IMPORT_TOOL,
    ];
    let requests = model.take_requests();
    assert_eq!(
        requests[0].tools,
        [&drive_tools[..], &[SPAWN_SUBAGENT_TOOL]].concat()
    );
    assert_eq!(requests[1].tools, drive_tools);
    let [PromptMessage::System(instruction), PromptMessage::User(task)] = requests[1].prompt.as_slice()
    else {
        panic!("a subagent starts from its instruction and the task alone");
    };
    assert!(instruction.starts_with("You are a subagent"));
    assert_eq!(task, "Count the project's files.");
    assert_eq!(
        requests[3].prompt.last(),
        Some(&PromptMessage::ToolResult {
            call_id: "call_1".into(),
            content: "There are 3 files.".into(),
        })
    );
}

#[sqlx::test(migrations = "../../../migrations")]
async fn a_subagent_gets_no_tools_in_its_last_round_and_answers(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let mut rounds = vec![vec![ModelEvent::ToolCall(spawn_subagent(
        "call_1",
        "Look forever.",
    ))]];
    rounds.extend((0..9).map(|n| vec![ModelEvent::ToolCall(run_bash(&format!("sub_{n}"), "ls"))]));
    rounds.push(vec![ModelEvent::Delta(Delta::Text("Enough.".into()))]);
    rounds.push(vec![ModelEvent::Delta(Delta::Text("Done.".into()))]);
    let model = FakeModel::answering_rounds(rounds);
    let sandbox = FakeSandbox::printing("");
    let turns = build_turn_service_with_onedrive(model.clone(), sandbox.clone(), build_report_drive());

    let (turn, _) = start_in_project_with_code(&db, &turns, alice, "Look").await;
    let generated = turns.generate(&turn, |_| {}, std::future::pending()).await;

    assert_eq!(sandbox.take_runs().len(), 9);
    let requests = model.take_requests();
    assert_eq!(requests.len(), 12);
    assert_eq!(requests[9].tools.len(), 4);
    assert!(requests[10].tools.is_empty());
    assert_eq!(
        requests[11].prompt.last(),
        Some(&PromptMessage::ToolResult {
            call_id: "call_1".into(),
            content: "Enough.".into(),
        })
    );
    let mut tx = db.write(alice).await.unwrap();
    let completed = turns.complete(&mut tx, generated).await.unwrap();
    assert_eq!(completed.reply.status(), MessageStatus::Complete);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn subagents_are_not_offered_without_other_tools(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let model = FakeModel::replying(vec![Delta::Text("Hi".into())]);
    let turns = build_turn_service_with_search(model.clone(), FakeWebSearch::finding(Vec::new()));

    let turn = start(&db, &turns, alice, build_first_message("Hi")).await;
    turns.generate(&turn, |_| {}, std::future::pending()).await;

    assert!(model.take_requests()[0].tools.is_empty());
}

#[sqlx::test(migrations = "../../../migrations")]
async fn chats_live_in_projects_and_one_from_before_takes_no_new_turns(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let turns = build_turn_service(FakeModel::replying(Vec::new()));
    let old = start(&db, &turns, alice, build_first_message("Before projects")).await;
    unlink_conversation(&db, old.conversation_id).await;

    let mut tx = db.write(alice).await.unwrap();
    let new_outside = turns.start(&mut tx, build_first_message("Nowhere")).await;
    let follow_up = turns
        .start(
            &mut tx,
            StartTurn {
                conversation_id: Some(old.conversation_id),
                parent_id: Some(old.user_message.id()),
                ..build_first_message("Still here?")
            },
        )
        .await;

    assert!(matches!(new_outside, Err(StartTurnError::ProjectRequired)));
    assert!(matches!(follow_up, Err(StartTurnError::ProjectRequired)));
}
