#![allow(clippy::unwrap_used)]

mod common;

use chat_application::{
    CreateProjectError, DeleteProjectError, GetProjectError, ProjectMemberView, UpdateProject,
    UpdateProjectError,
};
use chat_domain::{ConversationsOnProjectDelete, ProjectInstructions, ProjectName, ProjectRole};
use shared_application::Db;
use shared_domain::Actor;

use common::{
    FakeModel, add_project_member, build_first_message, build_project_service, build_turn_service,
    create_named_user, create_project, create_user, describe_project, link_conversation, start,
};

fn rename_to(version: i64, name: &str) -> UpdateProject {
    UpdateProject {
        version,
        name: Some(ProjectName::parse(name).unwrap()),
        description: None,
        instructions: None,
    }
}

#[sqlx::test(migrations = "../../../migrations")]
async fn the_creator_becomes_admin_and_names_are_unique_ignoring_case(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_named_user(&db, "Alice").await;
    let bob = create_user(&db).await;
    let id = create_project(&db, alice, "Q3 Launch").await;

    let mut tx = db.read(alice).await.unwrap();
    let detail = build_project_service().get_detail(&mut tx, id).await.unwrap();
    assert_eq!(detail.role, ProjectRole::Admin);
    assert_eq!(
        detail.project.members,
        vec![ProjectMemberView {
            user_id: alice.user_id().unwrap(),
            role: ProjectRole::Admin,
            name: "Alice".to_owned(),
            email: "alice@example.com".to_owned(),
        }]
    );
    drop(tx);

    let mut tx = db.write(bob).await.unwrap();
    let taken = build_project_service()
        .create(&mut tx, describe_project("q3 launch"))
        .await;
    assert!(matches!(taken, Err(CreateProjectError::NameTaken)));

    let mut tx = db.write(Actor::System).await.unwrap();
    let system = build_project_service()
        .create(&mut tx, describe_project("Ops"))
        .await;
    assert!(matches!(system, Err(CreateProjectError::Forbidden)));
}

#[sqlx::test(migrations = "../../../migrations")]
async fn members_list_their_projects_with_live_conversation_counts(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let bob = create_user(&db).await;
    let launch = create_project(&db, alice, "Launch").await;
    let hiring = create_project(&db, alice, "Hiring").await;
    create_project(&db, bob, "Bob's").await;
    add_project_member(&db, hiring, bob, "guest").await;

    let turns = build_turn_service(FakeModel::replying(Vec::new()));
    for text in ["one", "two"] {
        let turn = start(&db, &turns, alice, build_first_message(text)).await;
        link_conversation(&db, launch, turn.conversation_id).await;
    }

    let mut tx = db.read(alice).await.unwrap();
    let projects = build_project_service().list(&mut tx, None, 10).await.unwrap();
    let listed: Vec<_> = projects
        .iter()
        .map(|p| (p.name.as_str(), p.conversation_count, p.role))
        .collect();
    assert_eq!(
        listed,
        vec![
            ("Launch", 2, ProjectRole::Admin),
            ("Hiring", 0, ProjectRole::Admin)
        ]
    );

    let next = build_project_service()
        .list(&mut tx, Some(projects[0].to_cursor()), 10)
        .await
        .unwrap();
    assert_eq!(next.iter().map(|p| p.id).collect::<Vec<_>>(), vec![hiring]);

    let detail = build_project_service().get_detail(&mut tx, launch).await.unwrap();
    assert_eq!(detail.project.conversation_count, 2);
    assert_eq!(detail.project.last_activity_at, projects[0].last_activity_at);
    drop(tx);

    let mut tx = db.read(bob).await.unwrap();
    let names: Vec<_> = build_project_service()
        .list(&mut tx, None, 10)
        .await
        .unwrap()
        .into_iter()
        .map(|p| (p.name, p.role))
        .collect();
    assert!(names.contains(&("Hiring".to_owned(), ProjectRole::Guest)));
    assert!(!names.iter().any(|(name, _)| name == "Launch"));
}

#[sqlx::test(migrations = "../../../migrations")]
async fn strangers_cannot_see_a_project(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let mallory = create_user(&db).await;
    let id = create_project(&db, alice, "Launch").await;

    let mut tx = db.read(mallory).await.unwrap();
    let seen = build_project_service().get_detail(&mut tx, id).await;
    assert!(matches!(seen, Err(GetProjectError::NotFound)));
    drop(tx);

    let mut tx = db.write(mallory).await.unwrap();
    let renamed = build_project_service()
        .update(&mut tx, id, rename_to(1, "Mine"))
        .await;
    assert!(matches!(renamed, Err(UpdateProjectError::NotFound)));
    drop(tx);

    let mut tx = db.write(mallory).await.unwrap();
    let deleted = build_project_service()
        .delete(&mut tx, id, ConversationsOnProjectDelete::Delete)
        .await;
    assert!(matches!(deleted, Err(DeleteProjectError::NotFound)));
}

#[sqlx::test(migrations = "../../../migrations")]
async fn members_edit_at_the_loaded_version_and_guests_cannot(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let bob = create_user(&db).await;
    let gina = create_user(&db).await;
    let id = create_project(&db, alice, "Launch").await;
    create_project(&db, alice, "Hiring").await;
    add_project_member(&db, id, bob, "member").await;
    add_project_member(&db, id, gina, "guest").await;
    let projects = build_project_service();

    let mut tx = db.write(bob).await.unwrap();
    let edit = UpdateProject {
        version: 1,
        name: None,
        description: None,
        instructions: Some(ProjectInstructions::parse("Answer in Czech.").unwrap()),
    };
    projects.update(&mut tx, id, edit).await.unwrap();
    let detail = projects.get_detail(&mut tx, id).await.unwrap();
    tx.commit(()).await.unwrap().into_inner();
    assert_eq!(detail.project.name, "Launch");
    assert_eq!(detail.project.instructions, "Answer in Czech.");
    assert_eq!(detail.project.version, 2);
    assert_eq!(detail.role, ProjectRole::Member);

    let mut tx = db.write(alice).await.unwrap();
    let stale = projects.update(&mut tx, id, rename_to(1, "Relaunch")).await;
    assert!(matches!(stale, Err(UpdateProjectError::Stale)));
    drop(tx);

    let mut tx = db.write(alice).await.unwrap();
    let taken = projects.update(&mut tx, id, rename_to(2, "HIRING")).await;
    assert!(matches!(taken, Err(UpdateProjectError::NameTaken)));
    drop(tx);

    let mut tx = db.write(gina).await.unwrap();
    let guest = projects.update(&mut tx, id, rename_to(2, "Mine")).await;
    assert!(matches!(guest, Err(UpdateProjectError::Forbidden)));
}

#[sqlx::test(migrations = "../../../migrations")]
async fn only_admins_delete_and_choose_what_happens_to_conversations(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let bob = create_user(&db).await;
    let purge = create_project(&db, alice, "Purge").await;
    let keep = create_project(&db, alice, "Keep").await;
    add_project_member(&db, purge, bob, "member").await;
    let turns = build_turn_service(FakeModel::replying(Vec::new()));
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
    let projects = build_project_service();

    let mut tx = db.write(bob).await.unwrap();
    let member = projects
        .delete(&mut tx, purge, ConversationsOnProjectDelete::Delete)
        .await;
    assert!(matches!(member, Err(DeleteProjectError::Forbidden)));
    drop(tx);

    let mut tx = db.write(alice).await.unwrap();
    let deleted = projects
        .delete(&mut tx, purge, ConversationsOnProjectDelete::Delete)
        .await
        .unwrap();
    let archived = projects
        .delete(&mut tx, keep, ConversationsOnProjectDelete::Archive)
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
    let projects_left: i64 = sqlx::query_scalar("SELECT count(*) FROM projects")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    assert_eq!(rows, vec![(kept.0, true), (outside.0, false)]);
    assert_eq!(projects_left, 0);
}
