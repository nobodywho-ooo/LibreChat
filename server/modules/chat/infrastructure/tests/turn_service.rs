#![allow(clippy::unwrap_used)]

mod common;

use chat_application::{Delta, StartTurn, StartTurnError};
use chat_domain::{Author, ContentPart, MessageId, MessageStatus, MessageText, Title};
use shared_application::Db;

use common::{FakeModel, build_first_message, build_turn_service, create_user, start};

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
        .generate(&turn, |part, _| streamed.push(part.0), std::future::pending())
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
    let generated = turns.generate(&turn, |_, _| {}, std::future::pending()).await;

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
    let generate = turns.generate(&turn, |_, _| {}, async {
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

    let generated = turns.generate(&turn, |_, _| {}, std::future::pending()).await;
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
    let generated = turns.generate(&first, |_, _| {}, std::future::pending()).await;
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
