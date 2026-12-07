#![allow(clippy::unwrap_used)]

mod common;

use chat_application::Delta;
use chat_infrastructure::frames::{Frame, FrameEvent};
use chat_infrastructure::{Generations, TurnRunner, UserEvents};
use futures::StreamExt;
use serde_json::Value;
use shared_application::Db;

use common::{
    FakeModel, build_conversation_service, build_first_message, build_turn_service, create_user, start,
};

fn parse_frame(frame: &Frame) -> Value {
    serde_json::from_str(&frame.data).unwrap()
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
