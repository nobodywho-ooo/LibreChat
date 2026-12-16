#![allow(dead_code)]

use projects_application::{CreateProject, ProjectService};
use projects_domain::{ProjectDescription, ProjectInstructions, ProjectName};
use projects_infrastructure::{PgProjectJobs, PgProjectRepository, Projects};
use shared_application::Db;
use shared_domain::{Actor, ProjectId, Role, UserId};
use uuid::Uuid;

pub fn build_project_service() -> Projects {
    ProjectService::new(PgProjectRepository, PgProjectJobs)
}

pub fn describe_project(name: &str) -> CreateProject {
    CreateProject {
        name: ProjectName::parse(name).unwrap(),
        description: ProjectDescription::default(),
        instructions: ProjectInstructions::default(),
    }
}

pub async fn create_project(db: &Db, actor: Actor, name: &str) -> ProjectId {
    let mut tx = db.write(actor).await.unwrap();
    let id = build_project_service()
        .create(&mut tx, describe_project(name))
        .await
        .unwrap();
    tx.commit(id).await.unwrap().into_inner()
}

// Stand-in for member management until it has a use case.
pub async fn add_project_member(db: &Db, project: ProjectId, member: Actor, role: &str) {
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

pub async fn create_conversation_in(db: &Db, project: ProjectId, creator: Actor) -> Uuid {
    let id = Uuid::now_v7();
    let mut tx = db.write(Actor::System).await.unwrap();
    sqlx::query("INSERT INTO conversations (id, created_by_user_id) VALUES ($1, $2)")
        .bind(id)
        .bind(creator.user_id().unwrap().0)
        .execute(tx.conn())
        .await
        .unwrap();
    sqlx::query("INSERT INTO project_conversations (conversation_id, project_id) VALUES ($1, $2)")
        .bind(id)
        .bind(project.0)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit(id).await.unwrap().into_inner()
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
