#![allow(clippy::unwrap_used)]

mod common;

use projects_application::{
    AddMemberError, ChangeMemberRoleError, CreateProjectError, DeleteProjectError, GetProjectError,
    ListMemberCandidatesError, ProjectMemberView, RemoveMemberError, UpdateProject, UpdateProjectError,
};
use projects_domain::{ProjectInstructions, ProjectName, ProjectRole};
use serde_json::json;
use shared_application::{Db, PageRequest};
use shared_domain::{Actor, ConversationsOnProjectDelete, UserId};

use common::{
    add_project_member, build_project_service, create_conversation_in, create_named_user, create_project,
    create_user, describe_project, list_queued_jobs,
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
    add_project_member(&db, alice, hiring, bob, ProjectRole::Guest).await;

    for _ in 0..2 {
        create_conversation_in(&db, launch, alice).await;
    }

    let mut tx = db.read(alice).await.unwrap();
    let projects = build_project_service()
        .list(&mut tx, PageRequest::first(1))
        .await
        .unwrap();
    let listed: Vec<_> = projects
        .items
        .iter()
        .map(|p| (p.name.as_str(), p.conversation_count, p.role))
        .collect();
    assert_eq!(listed, vec![("Launch", 2, ProjectRole::Admin)]);

    let next = build_project_service()
        .list(&mut tx, projects.request_next(10).unwrap())
        .await
        .unwrap();
    assert_eq!(next.items.iter().map(|p| p.id).collect::<Vec<_>>(), vec![hiring]);
    assert_eq!(next.next, None);

    let detail = build_project_service().get_detail(&mut tx, launch).await.unwrap();
    assert_eq!(detail.project.conversation_count, 2);
    assert_eq!(
        detail.project.last_activity_at,
        projects.items[0].last_activity_at
    );
    drop(tx);

    let mut tx = db.read(bob).await.unwrap();
    let names: Vec<_> = build_project_service()
        .list(&mut tx, PageRequest::first(10))
        .await
        .unwrap()
        .items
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
    add_project_member(&db, alice, id, bob, ProjectRole::Member).await;
    add_project_member(&db, alice, id, gina, ProjectRole::Guest).await;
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
async fn only_admins_delete_and_chat_is_asked_to_remove_the_conversations(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let bob = create_user(&db).await;
    let purge = create_project(&db, alice, "Purge").await;
    let keep = create_project(&db, alice, "Keep").await;
    add_project_member(&db, alice, purge, bob, ProjectRole::Member).await;
    let projects = build_project_service();

    let mut tx = db.write(bob).await.unwrap();
    let member = projects
        .delete(&mut tx, purge, ConversationsOnProjectDelete::Delete)
        .await;
    assert!(matches!(member, Err(DeleteProjectError::Forbidden)));
    drop(tx);

    let mut tx = db.write(alice).await.unwrap();
    projects
        .delete(&mut tx, purge, ConversationsOnProjectDelete::Delete)
        .await
        .unwrap();
    projects
        .delete(&mut tx, keep, ConversationsOnProjectDelete::Archive)
        .await
        .unwrap();
    tx.commit(()).await.unwrap().into_inner();

    let mut tx = db.read(Actor::System).await.unwrap();
    let projects_left: i64 = sqlx::query_scalar("SELECT count(*) FROM projects")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    drop(tx);
    assert_eq!(projects_left, 0);
    let alice_id = alice.user_id().unwrap().0;
    assert_eq!(
        list_queued_jobs(&db, "chat_remove_project_conversations").await,
        vec![
            json!({ "project_id": purge.0, "action": "delete", "on_behalf_of": alice_id }),
            json!({ "project_id": keep.0, "action": "archive", "on_behalf_of": alice_id }),
        ]
    );
}

#[sqlx::test(migrations = "../../../migrations")]
async fn creating_and_deleting_a_project_each_queue_a_sandbox_sync(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let id = create_project(&db, alice, "Sandboxed").await;

    let mut tx = db.write(alice).await.unwrap();
    build_project_service()
        .delete(&mut tx, id, ConversationsOnProjectDelete::Delete)
        .await
        .unwrap();
    tx.commit(()).await.unwrap().into_inner();

    let job = json!({ "project_id": id.0, "on_behalf_of": alice.user_id().unwrap().0 });
    assert_eq!(
        list_queued_jobs(&db, "projects_sync_sandbox").await,
        vec![job.clone(), job]
    );
}

#[sqlx::test(migrations = "../../../migrations")]
async fn admins_see_who_can_still_join(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_named_user(&db, "Alice").await;
    let bob = create_named_user(&db, "Bob").await;
    let erin = create_named_user(&db, "Erin").await;
    let mallory = create_named_user(&db, "Mallory").await;
    let id = create_project(&db, alice, "Launch").await;
    add_project_member(&db, alice, id, bob, ProjectRole::Member).await;
    let projects = build_project_service();

    let mut tx = db.read(alice).await.unwrap();
    let candidates = projects.list_member_candidates(&mut tx, id).await.unwrap();
    let emails: Vec<_> = candidates.iter().map(|c| c.email.as_str()).collect();
    assert_eq!(emails, vec!["erin@example.com", "mallory@example.com"]);
    assert_eq!(candidates[0].user_id, erin.user_id().unwrap());
    drop(tx);

    let mut tx = db.read(bob).await.unwrap();
    let member = projects.list_member_candidates(&mut tx, id).await;
    assert!(matches!(member, Err(ListMemberCandidatesError::Forbidden)));
    drop(tx);

    let mut tx = db.read(mallory).await.unwrap();
    let stranger = projects.list_member_candidates(&mut tx, id).await;
    assert!(matches!(stranger, Err(ListMemberCandidatesError::NotFound)));
}

#[sqlx::test(migrations = "../../../migrations")]
async fn only_admins_manage_members_and_a_project_keeps_an_admin(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let bob = create_named_user(&db, "Bob").await;
    let gina = create_user(&db).await;
    let mallory = create_user(&db).await;
    let id = create_project(&db, alice, "Launch").await;
    let projects = build_project_service();
    let [alice_id, bob_id, gina_id] = [alice, bob, gina].map(|a| a.user_id().unwrap());

    let mut tx = db.write(alice).await.unwrap();
    projects
        .add_member(&mut tx, id, bob_id, ProjectRole::Member)
        .await
        .unwrap();
    projects
        .add_member(&mut tx, id, gina_id, ProjectRole::Guest)
        .await
        .unwrap();
    let again = projects.add_member(&mut tx, id, bob_id, ProjectRole::Guest).await;
    assert!(matches!(again, Err(AddMemberError::AlreadyMember)));
    tx.commit(()).await.unwrap().into_inner();

    let mut tx = db.write(alice).await.unwrap();
    let unknown = projects
        .add_member(&mut tx, id, UserId::new(), ProjectRole::Guest)
        .await;
    assert!(matches!(unknown, Err(AddMemberError::UserNotFound)));
    drop(tx);

    let mut tx = db.write(bob).await.unwrap();
    let member = projects.remove_member(&mut tx, id, gina_id).await;
    assert!(matches!(member, Err(RemoveMemberError::Forbidden)));
    drop(tx);

    let mut tx = db.write(mallory).await.unwrap();
    let stranger = projects
        .change_member_role(&mut tx, id, gina_id, ProjectRole::Admin)
        .await;
    assert!(matches!(stranger, Err(ChangeMemberRoleError::NotFound)));
    drop(tx);

    let mut tx = db.write(alice).await.unwrap();
    let last = projects.remove_member(&mut tx, id, alice_id).await;
    assert!(matches!(last, Err(RemoveMemberError::LastAdmin)));
    let demoted = projects
        .change_member_role(&mut tx, id, alice_id, ProjectRole::Member)
        .await;
    assert!(matches!(demoted, Err(ChangeMemberRoleError::LastAdmin)));
    let outsider = projects
        .change_member_role(&mut tx, id, mallory.user_id().unwrap(), ProjectRole::Guest)
        .await;
    assert!(matches!(outsider, Err(ChangeMemberRoleError::NotMember)));
    tx.commit(()).await.unwrap().into_inner();

    let mut tx = db.write(alice).await.unwrap();
    projects
        .change_member_role(&mut tx, id, bob_id, ProjectRole::Admin)
        .await
        .unwrap();
    projects.remove_member(&mut tx, id, gina_id).await.unwrap();
    projects.remove_member(&mut tx, id, alice_id).await.unwrap();
    tx.commit(()).await.unwrap().into_inner();

    let mut tx = db.read(bob).await.unwrap();
    let detail = projects.get_detail(&mut tx, id).await.unwrap();
    assert_eq!(
        detail.project.members,
        vec![ProjectMemberView {
            user_id: bob_id,
            role: ProjectRole::Admin,
            name: "Bob".to_owned(),
            email: "bob@example.com".to_owned(),
        }]
    );
    drop(tx);

    let mut tx = db.read(alice).await.unwrap();
    let gone = projects.get_detail(&mut tx, id).await;
    assert!(matches!(gone, Err(GetProjectError::NotFound)));
}

#[sqlx::test(migrations = "../../../migrations")]
async fn project_changes_are_published_to_the_audit_log(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_user(&db).await;
    let bob = create_user(&db).await;
    let id = create_project(&db, alice, "Launch").await;
    let projects = build_project_service();
    let bob_id = bob.user_id().unwrap();

    let mut tx = db.write(alice).await.unwrap();
    projects
        .update(&mut tx, id, rename_to(1, "Launch"))
        .await
        .unwrap();
    let edit = UpdateProject {
        version: 1,
        name: Some(ProjectName::parse("Relaunch").unwrap()),
        description: None,
        instructions: Some(ProjectInstructions::parse("Answer in Czech.").unwrap()),
    };
    projects.update(&mut tx, id, edit).await.unwrap();
    projects
        .add_member(&mut tx, id, bob_id, ProjectRole::Guest)
        .await
        .unwrap();
    projects
        .change_member_role(&mut tx, id, bob_id, ProjectRole::Guest)
        .await
        .unwrap();
    projects
        .change_member_role(&mut tx, id, bob_id, ProjectRole::Member)
        .await
        .unwrap();
    projects.remove_member(&mut tx, id, bob_id).await.unwrap();
    projects
        .delete(&mut tx, id, ConversationsOnProjectDelete::Archive)
        .await
        .unwrap();
    tx.commit(()).await.unwrap().into_inner();

    let alice_id = alice.user_id().unwrap().0;
    let jobs = list_queued_jobs(&db, "audit_record_entry").await;
    assert!(jobs.iter().all(|job| job["on_behalf_of"] == json!(alice_id)));
    let events: Vec<_> = jobs.into_iter().map(|job| job["event"].clone()).collect();
    assert_eq!(
        events,
        vec![
            json!({ "action": "project_created", "project_id": id.0, "name": "Launch" }),
            json!({
                "action": "project_updated",
                "project_id": id.0,
                "changes": [
                    { "field": "name", "old": "Launch", "new": "Relaunch" },
                    { "field": "instructions", "old": "", "new": "Answer in Czech." },
                ],
            }),
            json!({ "action": "project_member_added", "project_id": id.0, "member_id": bob_id.0, "role": "guest" }),
            json!({
                "action": "project_member_role_changed",
                "project_id": id.0,
                "member_id": bob_id.0,
                "old_role": "guest",
                "new_role": "member",
            }),
            json!({ "action": "project_member_removed", "project_id": id.0, "member_id": bob_id.0, "role": "member" }),
            json!({ "action": "project_deleted", "project_id": id.0, "name": "Relaunch", "conversations": "archive" }),
        ]
    );
}
