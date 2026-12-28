#![allow(clippy::unwrap_used)]

mod common;

use chat_application::{
    DeleteConversationError, GetConversationError, MoveConversationError, ProjectFilter,
    RemoveProjectConversationsError, StartTurn,
};
use chat_domain::{ConversationId, Title};
use shared_application::{Db, PageRequest};
use shared_domain::{Actor, ConversationsOnProjectDelete, ProjectId};

use common::{
    FakeModel, build_conversation_service, build_first_message, build_turn_service, create_project_with,
    create_user, link_conversation, list_audit_events, start, unlink_conversation,
};
use serde_json::json;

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
    let conversations = build_conversation_service();
    let first_page = conversations
        .list(&mut tx, ProjectFilter::Any, PageRequest::first(2))
        .await
        .unwrap();
    let rest = conversations
        .list(&mut tx, ProjectFilter::Any, first_page.request_next(2).unwrap())
        .await
        .unwrap();

    assert_eq!(rest.next, None);
    let ids: Vec<_> = first_page.items.iter().chain(&rest.items).map(|c| c.id).collect();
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

#[sqlx::test(migrations = "../../../migrations")]
async fn a_deleted_projects_conversations_are_deleted_or_archived_by_a_job(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let turns = build_turn_service(FakeModel::replying(Vec::new()));
    let (purge, keep) = (ProjectId::new(), ProjectId::new());
    let purged = start(&db, &turns, alice, build_first_message("purged"))
        .await
        .conversation_id;
    let kept = start(&db, &turns, alice, build_first_message("kept"))
        .await
        .conversation_id;
    let outside = start(&db, &turns, alice, build_first_message("outside"))
        .await
        .conversation_id;
    link_conversation(&db, purge, purged).await;
    link_conversation(&db, keep, kept).await;
    unlink_conversation(&db, outside).await;
    let conversations = build_conversation_service();

    let mut tx = db.write(alice).await.unwrap();
    let by_user = conversations
        .remove_by_project(&mut tx, purge, ConversationsOnProjectDelete::Delete)
        .await;
    assert!(matches!(by_user, Err(RemoveProjectConversationsError::Forbidden)));
    drop(tx);

    let mut tx = db.write(Actor::System).await.unwrap();
    let deleted = conversations
        .remove_by_project(&mut tx, purge, ConversationsOnProjectDelete::Delete)
        .await
        .unwrap();
    let archived = conversations
        .remove_by_project(&mut tx, keep, ConversationsOnProjectDelete::Archive)
        .await
        .unwrap();
    tx.commit(()).await.unwrap().into_inner();
    assert_eq!(deleted, vec![purged]);
    assert!(archived.is_empty());

    let mut tx = db.read(Actor::System).await.unwrap();
    let rows: Vec<(uuid::Uuid, bool)> =
        sqlx::query_as("SELECT id, archived_at IS NOT NULL FROM conversations ORDER BY created_at")
            .fetch_all(tx.conn())
            .await
            .unwrap();
    let links_left: i64 = sqlx::query_scalar("SELECT count(*) FROM project_conversations")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    assert_eq!(rows, vec![(kept.0, true), (outside.0, false)]);
    assert_eq!(links_left, 0);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn participants_move_a_conversation_into_projects_they_may_edit(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let gina = create_user(&db).await;
    let launch = create_project_with(&db, &[(alice, "admin"), (gina, "guest")]).await;
    let hiring = create_project_with(&db, &[(gina, "admin")]).await;
    let home = create_project_with(&db, &[(alice, "admin")]).await;
    let turns = build_turn_service(FakeModel::replying(Vec::new()));
    let mut first = build_first_message("hi");
    first.project = Some(home);
    let conversation = start(&db, &turns, alice, first).await.conversation_id;
    let conversations = build_conversation_service();

    let mut tx = db.write(alice).await.unwrap();
    let moved = conversations
        .move_to_project(&mut tx, conversation, launch)
        .await
        .unwrap();
    tx.commit(()).await.unwrap().into_inner();
    assert_eq!(
        (moved.previous_project, moved.project),
        (Some(home), Some(launch))
    );

    let mut tx = db.write(alice).await.unwrap();
    let not_a_member = conversations.move_to_project(&mut tx, conversation, hiring).await;
    assert!(matches!(not_a_member, Err(MoveConversationError::Forbidden)));
    drop(tx);

    let mut tx = db.write(gina).await.unwrap();
    let not_a_participant = conversations.move_to_project(&mut tx, conversation, launch).await;
    assert!(matches!(not_a_participant, Err(MoveConversationError::Forbidden)));
    drop(tx);

    let mut tx = db.write(alice).await.unwrap();
    let back = conversations
        .move_to_project(&mut tx, conversation, home)
        .await
        .unwrap();
    tx.commit(()).await.unwrap().into_inner();
    assert_eq!((back.previous_project, back.project), (Some(launch), Some(home)));
}

#[sqlx::test(migrations = "../../../migrations")]
async fn project_members_read_and_join_each_others_conversations(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let marek = create_user(&db).await;
    let john = create_user(&db).await;
    let stranger = create_user(&db).await;
    let science = create_project_with(&db, &[(marek, "admin"), (john, "guest")]).await;
    let turns = build_turn_service(FakeModel::replying(Vec::new()));
    let first = StartTurn {
        project: Some(science),
        ..build_first_message("hi")
    };
    let started = start(&db, &turns, marek, first).await;
    let conversation = started.conversation_id;
    let conversations = build_conversation_service();

    let in_science = list_with_projects(&db, john, ProjectFilter::Only(science)).await;
    assert_eq!(in_science, vec![(conversation, Some(science))]);
    assert!(list_with_projects(&db, john, ProjectFilter::Any).await.is_empty());
    let mut tx = db.read(john).await.unwrap();
    conversations.get_detail(&mut tx, conversation).await.unwrap();
    drop(tx);

    let mut tx = db.read(stranger).await.unwrap();
    let hidden = conversations.get_detail(&mut tx, conversation).await;
    assert!(matches!(hidden, Err(GetConversationError::NotFound)));
    drop(tx);
    assert!(
        list_with_projects(&db, stranger, ProjectFilter::Only(science))
            .await
            .is_empty()
    );

    let reply = StartTurn {
        conversation_id: Some(conversation),
        parent_id: Some(started.user_message.id()),
        ..build_first_message("me too")
    };
    let joined = start(&db, &turns, john, reply).await;
    let john_id = john.user_id().unwrap();
    assert!(joined.participants.contains(&john_id));
    assert_eq!(
        list_with_projects(&db, john, ProjectFilter::Any).await,
        vec![(conversation, Some(science))]
    );

    let mut tx = db.write(john).await.unwrap();
    let delete = conversations.delete(&mut tx, conversation).await;
    assert!(matches!(delete, Err(DeleteConversationError::Forbidden)));
}

async fn list_with_projects(
    db: &Db,
    actor: Actor,
    filter: ProjectFilter,
) -> Vec<(ConversationId, Option<ProjectId>)> {
    let mut tx = db.read(actor).await.unwrap();
    let page = build_conversation_service()
        .list(&mut tx, filter, PageRequest::first(10))
        .await
        .unwrap();
    tx.commit(page.items.into_iter().map(|c| (c.id, c.project)).collect())
        .await
        .unwrap()
        .into_inner()
}

#[sqlx::test(migrations = "../../../migrations")]
async fn conversations_are_listed_by_project_and_chats_outside_projects_nowhere(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let turns = build_turn_service(FakeModel::replying(Vec::new()));
    let project = create_project_with(&db, &[(alice, "member")]).await;
    let mut first = build_first_message("inside");
    first.project = Some(project);
    let inside = start(&db, &turns, alice, first).await.conversation_id;
    let outside = start(&db, &turns, alice, build_first_message("outside"))
        .await
        .conversation_id;
    unlink_conversation(&db, outside).await;

    assert_eq!(
        list_with_projects(&db, alice, ProjectFilter::Only(project)).await,
        [(inside, Some(project))]
    );
    assert_eq!(
        list_with_projects(&db, alice, ProjectFilter::Any).await,
        [(inside, Some(project))]
    );
}

#[sqlx::test(migrations = "../../../migrations")]
async fn conversation_changes_are_published_to_the_audit_log(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let launch = create_project_with(&db, &[(alice, "admin")]).await;
    let hiring = create_project_with(&db, &[(alice, "admin")]).await;
    let turns = build_turn_service(FakeModel::replying(Vec::new()));
    let mut first = build_first_message("hi");
    first.project = Some(launch);
    let id = start(&db, &turns, alice, first).await.conversation_id;
    let conversations = build_conversation_service();

    let mut tx = db.write(alice).await.unwrap();
    for _ in 0..2 {
        conversations
            .rename(&mut tx, id, Title::parse("Plans").unwrap())
            .await
            .unwrap();
    }
    conversations.move_to_project(&mut tx, id, hiring).await.unwrap();
    conversations.move_to_project(&mut tx, id, hiring).await.unwrap();
    conversations.delete(&mut tx, id).await.unwrap();
    tx.commit(()).await.unwrap().into_inner();

    assert_eq!(
        list_audit_events(&db).await,
        vec![
            json!({ "action": "conversation_created", "conversation_id": id.0, "project_id": launch.0 }),
            json!({
                "action": "conversation_renamed",
                "conversation_id": id.0,
                "project_id": launch.0,
                "old_title": null,
                "new_title": "Plans",
            }),
            json!({
                "action": "conversation_moved",
                "conversation_id": id.0,
                "from_project_id": launch.0,
                "to_project_id": hiring.0,
            }),
            json!({
                "action": "conversation_deleted",
                "conversation_id": id.0,
                "project_id": hiring.0,
                "title": "Plans",
            }),
        ]
    );
}
