#![allow(clippy::unwrap_used)]

mod common;

use audit_application::{AuditUserView, ListAuditEntriesError, RecordAuditEntryError};
use audit_infrastructure::Audit;
use shared_application::{Db, PageRequest};
use shared_domain::{Actor, AuditEvent, ConversationId, ProjectRole};

use common::{build_entry, create_named_user, create_project_with, record};

#[sqlx::test(migrations = "../../../migrations")]
async fn members_read_their_projects_log_newest_first_and_strangers_see_nothing(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_named_user(&db, "Alice").await;
    let gina = create_named_user(&db, "Gina").await;
    let mallory = create_named_user(&db, "Mallory").await;
    let launch = create_project_with(&db, "Launch", &[(alice, "admin"), (gina, "guest")]).await;
    let hiring = create_project_with(&db, "Hiring", &[(alice, "admin")]).await;
    let conversation = ConversationId::new();

    let created = build_entry(
        0,
        alice,
        AuditEvent::ProjectCreated {
            project: launch,
            name: "Launch".to_owned(),
        },
    );
    record(&db, created.clone()).await;
    record(&db, created.clone()).await;
    let added = build_entry(
        1,
        alice,
        AuditEvent::ProjectMemberAdded {
            project: launch,
            member: gina.user_id().unwrap(),
            role: ProjectRole::Guest,
        },
    );
    record(&db, added.clone()).await;
    let moved = build_entry(
        2,
        alice,
        AuditEvent::ConversationMoved {
            conversation,
            from: Some(hiring),
            to: Some(launch),
        },
    );
    record(&db, moved.clone()).await;
    record(
        &db,
        build_entry(
            3,
            alice,
            AuditEvent::ConversationCreated {
                conversation,
                project: None,
            },
        ),
    )
    .await;

    let audit = Audit::default();
    let mut tx = db.read(gina).await.unwrap();
    let first = audit
        .list_by_project(&mut tx, launch, PageRequest::first(2))
        .await
        .unwrap();
    let rest = audit
        .list_by_project(&mut tx, launch, first.request_next(2).unwrap())
        .await
        .unwrap();
    drop(tx);
    let ids: Vec<_> = first.items.iter().chain(&rest.items).map(|e| e.id).collect();
    assert_eq!(ids, vec![moved.id(), added.id(), created.id()]);
    assert_eq!(rest.next, None);

    let added_view = &first.items[1];
    assert_eq!(added_view.event, *added.event());
    assert_eq!(
        added_view.actor,
        Some(AuditUserView {
            id: alice.user_id().unwrap(),
            name: "Alice".to_owned(),
            email: "alice@example.com".to_owned(),
        })
    );
    assert_eq!(added_view.member.as_ref().map(|m| m.name.as_str()), Some("Gina"));

    let mut tx = db.read(alice).await.unwrap();
    let hiring_log = audit
        .list_by_project(&mut tx, hiring, PageRequest::first(10))
        .await
        .unwrap();
    assert_eq!(
        hiring_log.items.iter().map(|e| e.id).collect::<Vec<_>>(),
        vec![moved.id()]
    );
    drop(tx);

    let mut tx = db.read(mallory).await.unwrap();
    let stranger = audit
        .list_by_project(&mut tx, launch, PageRequest::first(10))
        .await;
    assert!(matches!(stranger, Err(ListAuditEntriesError::NotFound)));
}

#[sqlx::test(migrations = "../../../migrations")]
async fn only_jobs_record_entries(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let alice = create_named_user(&db, "Alice").await;
    let launch = create_project_with(&db, "Launch", &[(alice, "admin")]).await;

    let mut tx = db.write(alice).await.unwrap();
    let entry = build_entry(
        0,
        alice,
        AuditEvent::ProjectCreated {
            project: launch,
            name: "Launch".to_owned(),
        },
    );
    let recorded = Audit::default().record(&mut tx, entry).await;
    assert!(matches!(recorded, Err(RecordAuditEntryError::Forbidden)));
    drop(tx);

    let mut tx = db.write(Actor::System).await.unwrap();
    let entries: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_entries")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    assert_eq!(entries, 0);
}
