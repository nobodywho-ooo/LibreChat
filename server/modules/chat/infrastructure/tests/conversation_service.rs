#![allow(clippy::unwrap_used)]

mod common;

use chat_application::{DeleteConversationError, GetConversationError};
use chat_domain::Title;
use shared_application::Db;

use common::{
    FakeModel, build_conversation_service, build_first_message, build_turn_service, create_user, start,
};

#[sqlx::test(migrations = "../../../migrations")]
async fn lists_own_conversations_newest_first_in_pages(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let bob = create_user(&db).await;
    let turns = build_turn_service(FakeModel::replying(Vec::new()));
    let mut started = Vec::new();
    for text in ["one", "two", "three"] {
        started.push(
            start(&db, &turns, alice, build_first_message(text))
                .await
                .conversation_id,
        );
    }
    start(&db, &turns, bob, build_first_message("bob's")).await;

    let mut tx = db.read(alice).await.unwrap();
    let first_page = build_conversation_service().list(&mut tx, None, 2).await.unwrap();
    let rest = build_conversation_service()
        .list(&mut tx, first_page.last().map(|c| c.to_cursor()), 2)
        .await
        .unwrap();

    let ids: Vec<_> = first_page.iter().chain(&rest).map(|c| c.id).collect();
    started.reverse();
    assert_eq!(ids, started);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn strangers_see_nothing_and_only_the_creator_deletes(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let bob = create_user(&db).await;
    let turn = start(
        &db,
        &build_turn_service(FakeModel::replying(Vec::new())),
        alice,
        build_first_message("Hi"),
    )
    .await;
    let id = turn.conversation_id;

    let mut tx = db.write(bob).await.unwrap();
    assert!(matches!(
        build_conversation_service().get_detail(&mut tx, id).await,
        Err(GetConversationError::NotFound)
    ));
    assert!(matches!(
        build_conversation_service().delete(&mut tx, id).await,
        Err(DeleteConversationError::NotFound)
    ));
    drop(tx);

    let mut tx = db.write(alice).await.unwrap();
    sqlx::query("INSERT INTO conversation_participants (conversation_id, user_id) VALUES ($1, $2)")
        .bind(id.0)
        .bind(bob.user_id().unwrap().0)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit(()).await.unwrap().into_inner();

    let mut tx = db.write(bob).await.unwrap();
    let renamed = build_conversation_service()
        .rename(&mut tx, id, Title::parse("Shared").unwrap())
        .await
        .unwrap();
    assert_eq!(renamed.title().map(Title::as_str), Some("Shared"));
    assert!(matches!(
        build_conversation_service().delete(&mut tx, id).await,
        Err(DeleteConversationError::Forbidden)
    ));
    tx.commit(()).await.unwrap().into_inner();

    let mut tx = db.write(alice).await.unwrap();
    assert_eq!(
        build_conversation_service()
            .get_detail(&mut tx, id)
            .await
            .unwrap()
            .messages
            .len(),
        1
    );
    build_conversation_service().delete(&mut tx, id).await.unwrap();
    assert!(matches!(
        build_conversation_service().get_detail(&mut tx, id).await,
        Err(GetConversationError::NotFound)
    ));
}
