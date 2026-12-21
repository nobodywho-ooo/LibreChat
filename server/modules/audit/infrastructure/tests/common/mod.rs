#![allow(dead_code)]

use audit_domain::{AuditEntry, AuditEntryId};
use audit_infrastructure::Audit;
use chrono::{DateTime, Utc};
use shared_application::Db;
use shared_domain::{Actor, AuditEvent, ProjectId, Role, UserId};
use uuid::Uuid;

pub async fn create_named_user(db: &Db, name: &str) -> Actor {
    let id = UserId::new();
    let mut tx = db.write(Actor::System).await.unwrap();
    sqlx::query("INSERT INTO users (id, identity_id, role, email, name) VALUES ($1, $2, 'USER', $3, $4)")
        .bind(id.0)
        .bind(Uuid::now_v7())
        .bind(format!("{}@example.com", name.to_lowercase()))
        .bind(name)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit(()).await.unwrap().into_inner();
    Actor::User { id, role: Role::User }
}

pub async fn create_project_with(db: &Db, name: &str, members: &[(Actor, &str)]) -> ProjectId {
    let id = ProjectId::new();
    let creator = members[0].0.user_id().unwrap();
    let mut tx = db.write(Actor::System).await.unwrap();
    sqlx::query("INSERT INTO projects (id, created_by_user_id, name) VALUES ($1, $2, $3)")
        .bind(id.0)
        .bind(creator.0)
        .bind(name)
        .execute(tx.conn())
        .await
        .unwrap();
    for (member, role) in members {
        sqlx::query(
            "INSERT INTO project_members (project_id, user_id, role) VALUES ($1, $2, $3::project_role)",
        )
        .bind(id.0)
        .bind(member.user_id().unwrap().0)
        .bind(*role)
        .execute(tx.conn())
        .await
        .unwrap();
    }
    tx.commit(()).await.unwrap().into_inner();
    id
}

pub fn build_entry(at_second: i64, actor: Actor, event: AuditEvent) -> AuditEntry {
    let occurred_at = DateTime::<Utc>::from_timestamp(1_800_000_000 + at_second, 0).unwrap();
    AuditEntry::new(AuditEntryId(Uuid::now_v7()), occurred_at, actor.user_id(), event)
}

pub async fn record(db: &Db, entry: AuditEntry) {
    let mut tx = db.write(Actor::System).await.unwrap();
    Audit::default().record(&mut tx, entry).await.unwrap();
    tx.commit(()).await.unwrap().into_inner();
}
