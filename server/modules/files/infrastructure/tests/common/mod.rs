#![allow(dead_code)]

use std::path::Path;

use files_infrastructure::{
    Files, HostProjectWorkspace, PgFileJobs, PgProjectMemberRepository, PgUserNameRepository,
};
use shared_application::Db;
use shared_domain::{Actor, ProjectId, ProjectRole, Role, UserId};
use shared_infrastructure::{SandboxWorkspaces, WorkspacesConfig};
use uuid::Uuid;

pub const MAX_UPLOAD_BYTES: u64 = 64;

pub fn build_file_service(workspaces: &Path) -> Files {
    let workspaces = SandboxWorkspaces::open(&WorkspacesConfig {
        dir: workspaces.to_owned(),
        max_upload_bytes: MAX_UPLOAD_BYTES,
    })
    .unwrap();
    Files::new(
        PgProjectMemberRepository,
        PgUserNameRepository,
        HostProjectWorkspace::new(workspaces, MAX_UPLOAD_BYTES),
        PgFileJobs,
    )
}

pub async fn create_project(db: &Db, admin: Actor, name: &str) -> ProjectId {
    let id = ProjectId::new();
    let admin = admin.user_id().unwrap();
    let mut tx = db.write(Actor::System).await.unwrap();
    sqlx::query("INSERT INTO projects (id, created_by_user_id, name) VALUES ($1, $2, $3)")
        .bind(id.0)
        .bind(admin.0)
        .bind(name)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit(()).await.unwrap().into_inner();
    add_project_member(
        db,
        id,
        Actor::User {
            id: admin,
            role: Role::User,
        },
        ProjectRole::Admin,
    )
    .await;
    id
}

pub async fn add_project_member(db: &Db, project: ProjectId, member: Actor, role: ProjectRole) {
    let role = match role {
        ProjectRole::Admin => "admin",
        ProjectRole::Member => "member",
        ProjectRole::Guest => "guest",
    };
    let mut tx = db.write(Actor::System).await.unwrap();
    sqlx::query("INSERT INTO project_members (project_id, user_id, role) VALUES ($1, $2, $3::project_role)")
        .bind(project.0)
        .bind(member.user_id().unwrap().0)
        .bind(role)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit(()).await.unwrap().into_inner();
}

pub async fn list_queued_jobs(db: &Db, queue: &str) -> Vec<serde_json::Value> {
    let mut tx = db.read(Actor::System).await.unwrap();
    let queued: Vec<serde_json::Value> = sqlx::query_scalar(
        "SELECT input FROM underway.task WHERE task_queue_name = $1 AND state = 'pending' ORDER BY id",
    )
    .bind(queue)
    .fetch_all(tx.conn())
    .await
    .unwrap();
    tx.commit(queued).await.unwrap().into_inner()
}

pub async fn create_user(db: &Db) -> Actor {
    create_named_user(db, "User").await
}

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
