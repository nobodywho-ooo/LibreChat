#![allow(clippy::unwrap_used)]

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use platform::{Config, Db, KratosClient};
use tower::ServiceExt;

fn app(pool: sqlx::PgPool) -> axum::Router {
    let config = Config::from_env().unwrap();
    let kratos = KratosClient::new(&config.kratos_public_url).unwrap();
    app::router(app::AppState {
        db: Db::from_pool(pool),
        kratos,
    })
}

#[sqlx::test(migrations = "../migrations")]
async fn ready_checks_database(pool: sqlx::PgPool) {
    let res = app(pool)
        .oneshot(Request::get("/health/ready").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert!(res.headers().contains_key("x-request-id"));
}

#[sqlx::test(migrations = "../migrations")]
async fn unported_api_route_is_501(pool: sqlx::PgPool) {
    let res = app(pool)
        .oneshot(Request::get("/api/convos").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NOT_IMPLEMENTED);
    let body = res.into_body().collect().await.unwrap().to_bytes();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json, serde_json::json!({ "code": "not_implemented" }));
}

#[sqlx::test(migrations = "../migrations")]
async fn user_without_session_is_401(pool: sqlx::PgPool) {
    let res = app(pool)
        .oneshot(Request::get("/api/user").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
}
