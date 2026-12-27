#![allow(clippy::unwrap_used)]

mod common;

use chat_application::{Delta, ModelEvent, StartTurn};
use chat_domain::{Tool, ToolCall, ToolRequest, WebSearchRequest, WebSource};
use chat_infrastructure::{Frame, FrameEvent};
use chat_infrastructure::{Generations, TurnRunner, UserEvents};
use futures::StreamExt;
use serde_json::{Value, json};
use shared_application::Db;

use common::{
    FakeModel, FakeWebSearch, Turns, build_conversation_service, build_first_message, build_turn_service,
    build_turn_service_with_search, create_user, start,
};

fn parse_frame(frame: &Frame) -> Value {
    serde_json::from_str(&frame.data).unwrap()
}

fn label_frame(frame: &Value) -> String {
    ["created", "final"]
        .into_iter()
        .find(|k| frame.get(k).is_some())
        .map_or_else(|| frame["event"].as_str().unwrap().to_owned(), str::to_owned)
}

async fn run_to_the_end(db: &Db, turns: &Turns, actor: shared_domain::Actor, input: StartTurn) -> Vec<Value> {
    let turn = start(db, turns, actor, input).await;
    let generations = Generations::default();
    let generation = generations
        .begin(turn.conversation_id, turn.participants.clone())
        .unwrap();
    let runner = TurnRunner::new(db.clone(), turns.clone(), generations, UserEvents::default());
    runner.run(actor, generation.clone(), turn).await;
    generation.subscribe().map(|f| parse_frame(&f)).collect().await
}

#[sqlx::test(migrations = "../../../migrations")]
async fn a_late_subscriber_replays_the_whole_turn_and_the_reply_is_stored(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let turns = build_turn_service(FakeModel::replying(vec![
        Delta::Think("Hmm".into()),
        Delta::Text("Hi".into()),
    ]));
    let turn = start(&db, &turns, alice, build_first_message("Hello")).await;
    let generations = Generations::default();
    let generation = generations
        .begin(turn.conversation_id, turn.participants.clone())
        .unwrap();
    assert!(generations.is_running(turn.conversation_id));

    tokio::spawn({
        let runner = TurnRunner::new(
            db.clone(),
            turns.clone(),
            generations.clone(),
            UserEvents::default(),
        );
        let (generation, turn) = (generation.clone(), turn.clone());
        async move { runner.run(alice, generation, turn).await }
    })
    .await
    .unwrap();

    let frames: Vec<Frame> = generation.subscribe().collect().await;
    let kinds: Vec<String> = frames
        .iter()
        .map(|f| {
            let v = parse_frame(f);
            ["created", "final"]
                .into_iter()
                .find(|k| v.get(k).is_some())
                .map_or_else(|| v["event"].as_str().unwrap().to_owned(), str::to_owned)
        })
        .collect();
    assert_eq!(
        kinds,
        [
            "created",
            "on_run_step",
            "on_reasoning_delta",
            "on_run_step",
            "on_message_delta",
            "title",
            "final"
        ]
    );
    assert!(frames.iter().all(|f| f.event == FrameEvent::Message));

    let last = parse_frame(frames.last().unwrap());
    assert_eq!(last["responseMessage"]["text"], "Hi");
    assert_eq!(
        last["responseMessage"]["parentMessageId"],
        last["requestMessage"]["messageId"]
    );
    assert_eq!(last["conversation"]["title"], "A fine title");

    let mut tx = db.read(alice).await.unwrap();
    let stored = build_conversation_service()
        .get_detail(&mut tx, turn.conversation_id)
        .await
        .unwrap();
    assert_eq!(stored.messages.len(), 2);
    assert!(!generations.is_running(turn.conversation_id));
}

#[sqlx::test(migrations = "../../../migrations")]
async fn a_subscriber_follows_live_frames_and_a_second_turn_waits(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let turns = build_turn_service(FakeModel::hanging_after(vec![Delta::Text("Half".into())]));
    let turn = start(&db, &turns, alice, build_first_message("Hello")).await;
    let generations = Generations::default();
    let generation = generations
        .begin(turn.conversation_id, turn.participants.clone())
        .unwrap();
    let mut frames = generation.subscribe();

    let running = tokio::spawn({
        let runner = TurnRunner::new(
            db.clone(),
            turns.clone(),
            generations.clone(),
            UserEvents::default(),
        );
        let (generation, turn) = (generation.clone(), turn.clone());
        async move { runner.run(alice, generation, turn).await }
    });

    assert!(
        parse_frame(&frames.next().await.unwrap())
            .get("created")
            .is_some()
    );
    assert!(
        generations
            .begin(turn.conversation_id, turn.participants.clone())
            .is_err()
    );

    generation.cancel();
    running.await.unwrap();
    let rest: Vec<Value> = frames.map(|f| parse_frame(&f)).collect().await;
    let last = rest.last().unwrap();
    assert_eq!(last["aborted"], true);
    assert_eq!(last["responseMessage"]["unfinished"], true);
    assert_eq!(last["responseMessage"]["text"], "Half");
}

#[sqlx::test(migrations = "../../../migrations")]
async fn a_search_streams_as_a_tool_step_with_its_sources_attached(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let call = ToolCall {
        id: "call_1".into(),
        request: ToolRequest::WebSearch(WebSearchRequest {
            query: "prague castle".into(),
        }),
    };
    let model = FakeModel::answering_rounds(vec![
        vec![ModelEvent::ToolCall(call)],
        vec![ModelEvent::Delta(Delta::Text(
            "In Prague.\\ue202turn0search0".into(),
        ))],
    ]);
    let search = FakeWebSearch::finding(vec![WebSource {
        title: "Prague".into(),
        url: "https://example.com/prague".into(),
        snippet: "Capital of Czechia".into(),
        highlights: vec![],
        published: None,
    }]);
    let turns = build_turn_service_with_search(model, search);
    let input = StartTurn {
        tools: vec![Tool::WebSearch],
        ..build_first_message("Where is the castle?")
    };

    let frames = run_to_the_end(&db, &turns, alice, input).await;

    assert_eq!(
        frames.iter().map(label_frame).collect::<Vec<_>>(),
        [
            "created",
            "on_run_step",
            "on_run_step_completed",
            "attachment",
            "on_run_step",
            "on_message_delta",
            "title",
            "final"
        ]
    );
    let tool_step = &frames[1]["data"];
    assert_eq!(tool_step["stepDetails"]["type"], "tool_calls");
    assert_eq!(
        tool_step["stepDetails"]["tool_calls"][0],
        json!({
            "id": "call_1",
            "type": "tool_call",
            "name": "web_search",
            "args": "{\"query\":\"prague castle\"}",
        })
    );
    let completed = &frames[2]["data"]["result"];
    assert_eq!(completed["id"], tool_step["id"]);
    assert_eq!(completed["tool_call"]["output"], "Found 1 sources.");
    assert_eq!(completed["tool_call"]["progress"], 1);

    let attachment = &frames[3]["data"];
    assert_eq!(attachment["type"], "web_search");
    assert_eq!(attachment["toolCallId"], "call_1");
    assert_eq!(
        attachment["web_search"],
        json!({
            "turn": 0,
            "organic": [{
                "title": "Prague",
                "link": "https://example.com/prague",
                "snippet": "Capital of Czechia",
                "position": 1,
            }],
        })
    );

    let reply = &frames.last().unwrap()["responseMessage"];
    assert_eq!(reply["content"][0]["type"], "tool_call");
    assert_eq!(reply["content"][0]["tool_call"]["name"], "web_search");
    assert_eq!(reply["attachments"], json!([attachment]));
}
