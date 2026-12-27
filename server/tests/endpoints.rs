#![allow(clippy::unwrap_used)]

use axum::body::Body;
use axum::http::{Request, StatusCode};
use chat_infrastructure::{Chat, VllmClient};
use files_infrastructure::{
    Files, HostProjectWorkspace, PgFileJobs, PgProjectMemberRepository, PgUserNameRepository,
};
use http_body_util::BodyExt;
use shared_application::Db;
use shared_infrastructure::{Config, KratosClient, SandboxWorkspaces, WorkspacesConfig};
use tower::ServiceExt;

fn build_app(pool: sqlx::PgPool, workspaces_dir: &std::path::Path) -> axum::Router {
    let config = Config::from_env().unwrap();
    let workspaces = SandboxWorkspaces::open(&WorkspacesConfig {
        dir: workspaces_dir.to_owned(),
        max_upload_bytes: 1024,
    })
    .unwrap();
    let kratos = KratosClient::new(&config.kratos_public_url).unwrap();
    let model = VllmClient::new(&config.vllm_base_url, None, &config.vllm_model).unwrap();
    let db = Db::from_pool(pool);
    server::AppState {
        db: db.clone(),
        kratos,
        user_management: user_management_infrastructure::Service::default(),
        chat: Chat::new(db, model, None, None, None, None),
        projects: projects_infrastructure::Projects::default(),
        files: Files::new(
            PgProjectMemberRepository,
            PgUserNameRepository,
            HostProjectWorkspace::new(workspaces, 1024),
            PgFileJobs,
        ),
        audit: audit_infrastructure::Audit::default(),
    }
    .build_router()
}

#[sqlx::test]
async fn ready_checks_database(pool: sqlx::PgPool) {
    let workspaces = tempfile::tempdir().unwrap();
    let res = build_app(pool, workspaces.path())
        .oneshot(Request::get("/health/ready").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert!(res.headers().contains_key("x-request-id"));
}

#[sqlx::test]
async fn unported_api_route_is_501(pool: sqlx::PgPool) {
    let workspaces = tempfile::tempdir().unwrap();
    let res = build_app(pool, workspaces.path())
        .oneshot(Request::get("/api/convos").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NOT_IMPLEMENTED);
    let body = res.into_body().collect().await.unwrap().to_bytes();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json, serde_json::json!({ "code": "not_implemented" }));
}

#[sqlx::test]
async fn user_without_session_is_401(pool: sqlx::PgPool) {
    let workspaces = tempfile::tempdir().unwrap();
    let res = build_app(pool, workspaces.path())
        .oneshot(Request::get("/api/user").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
}
