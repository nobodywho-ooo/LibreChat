#![allow(clippy::unwrap_used)]

mod common;

use chat_application::{Delta, SetFeedbackError};
use chat_domain::{ConversationId, Feedback, FeedbackTag, Message, MessageId, Rating};
use shared_application::Db;
use shared_domain::Actor;

use common::{
    FakeModel, build_conversation_service, build_feedback_service, build_first_message, build_turn_service,
    create_user, start,
};

async fn answer_first_message(db: &Db, actor: Actor, model: FakeModel) -> (Message, Message) {
    let turns = build_turn_service(model);
    let turn = start(db, &turns, actor, build_first_message("Hi")).await;
    let generated = turns.generate(&turn, |_, _| {}, std::future::pending()).await;
    let mut tx = db.write(actor).await.unwrap();
    let completed = turns.complete(&mut tx, generated).await.unwrap();
    tx.commit(()).await.unwrap().into_inner();
    (turn.user_message, completed.reply)
}

async fn set_feedback(
    db: &Db,
    actor: Actor,
    message_id: MessageId,
    feedback: Option<Feedback>,
) -> Result<Option<Feedback>, SetFeedbackError> {
    let mut tx = db.write(actor).await.unwrap();
    let result = build_feedback_service()
        .set_feedback(&mut tx, message_id, feedback)
        .await
        .map(|rated| rated.feedback);
    tx.commit(()).await.unwrap().into_inner();
    result
}

async fn read_own_feedback(
    db: &Db,
    actor: Actor,
    conversation_id: ConversationId,
    message_id: MessageId,
) -> Option<Feedback> {
    let mut tx = db.read(actor).await.unwrap();
    let detail = build_conversation_service()
        .get_detail(&mut tx, conversation_id)
        .await
        .unwrap();
    tx.commit(()).await.unwrap().into_inner();
    detail.feedback.get(&message_id).cloned()
}

async fn add_participant(db: &Db, conversation_id: ConversationId, actor: Actor) {
    let mut tx = db.write(Actor::System).await.unwrap();
    sqlx::query("INSERT INTO conversation_participants (conversation_id, user_id) VALUES ($1, $2)")
        .bind(conversation_id.0)
        .bind(actor.user_id().unwrap().0)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit(()).await.unwrap().into_inner();
}

fn thumbs_down(comment: &str) -> Feedback {
    Feedback::new(Rating::ThumbsDown, FeedbackTag::Inaccurate, Some(comment)).unwrap()
}

fn thumbs_up() -> Feedback {
    Feedback::new(Rating::ThumbsUp, FeedbackTag::ClearWellWritten, None).unwrap()
}

#[sqlx::test(migrations = "../../../migrations")]
async fn a_participant_sets_changes_and_clears_feedback_on_a_reply(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let (_, reply) =
        answer_first_message(&db, alice, FakeModel::replying(vec![Delta::Text("Hello".into())])).await;
    let conversation_id = reply.conversation_id();

    let stored = set_feedback(&db, alice, reply.id(), Some(thumbs_down("wrong year")))
        .await
        .unwrap();
    assert_eq!(stored, Some(thumbs_down("wrong year")));
    assert_eq!(
        read_own_feedback(&db, alice, conversation_id, reply.id()).await,
        Some(thumbs_down("wrong year"))
    );

    set_feedback(&db, alice, reply.id(), Some(thumbs_up()))
        .await
        .unwrap();
    assert_eq!(
        read_own_feedback(&db, alice, conversation_id, reply.id()).await,
        Some(thumbs_up())
    );

    assert_eq!(set_feedback(&db, alice, reply.id(), None).await.unwrap(), None);
    assert_eq!(
        read_own_feedback(&db, alice, conversation_id, reply.id()).await,
        None
    );
}

#[sqlx::test(migrations = "../../../migrations")]
async fn participants_see_only_their_own_feedback(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let bob = create_user(&db).await;
    let (_, reply) =
        answer_first_message(&db, alice, FakeModel::replying(vec![Delta::Text("Hello".into())])).await;
    let conversation_id = reply.conversation_id();
    add_participant(&db, conversation_id, bob).await;

    set_feedback(&db, alice, reply.id(), Some(thumbs_up()))
        .await
        .unwrap();
    set_feedback(&db, bob, reply.id(), Some(thumbs_down("too long")))
        .await
        .unwrap();

    assert_eq!(
        read_own_feedback(&db, alice, conversation_id, reply.id()).await,
        Some(thumbs_up())
    );
    assert_eq!(
        read_own_feedback(&db, bob, conversation_id, reply.id()).await,
        Some(thumbs_down("too long"))
    );
}

#[sqlx::test(migrations = "../../../migrations")]
async fn user_messages_and_errored_replies_cannot_be_rated(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let (user_message, _) =
        answer_first_message(&db, alice, FakeModel::replying(vec![Delta::Text("Hello".into())])).await;
    let (_, errored_reply) = answer_first_message(&db, alice, FakeModel::failing()).await;

    for message_id in [user_message.id(), errored_reply.id()] {
        assert!(matches!(
            set_feedback(&db, alice, message_id, Some(thumbs_up())).await,
            Err(SetFeedbackError::NotRateable)
        ));
    }
}

#[sqlx::test(migrations = "../../../migrations")]
async fn strangers_and_unknown_messages_are_not_found(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let mallory = create_user(&db).await;
    let (_, reply) =
        answer_first_message(&db, alice, FakeModel::replying(vec![Delta::Text("Hello".into())])).await;

    assert!(matches!(
        set_feedback(&db, mallory, reply.id(), Some(thumbs_up())).await,
        Err(SetFeedbackError::NotFound)
    ));
    assert!(matches!(
        set_feedback(&db, alice, MessageId::new(), Some(thumbs_up())).await,
        Err(SetFeedbackError::NotFound)
    ));
    assert_eq!(
        read_own_feedback(&db, alice, reply.conversation_id(), reply.id()).await,
        None
    );
}
