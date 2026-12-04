#![allow(clippy::unwrap_used)]

use axum::body::Body;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use chat_application::{Delta, LanguageModel, PromptMessage, PromptRole};
use chat_infrastructure::VllmClient;
use futures::{StreamExt, stream};
use serde_json::{Value, json};

const STREAM: &str = concat!(
    "data: {\"choices\":[{\"delta\":{\"role\":\"assistant\"}}]}\n\n",
    "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"Thinking \"}}]}\n\n",
    "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"done.\"}}]}\n\n",
    "data: {\"choices\":[{\"delta\":{\"content\":\"Ahoj, \"}}]}\n\n",
    "data: {\"choices\":[{\"delta\":{\"content\":\"světe!\"}}]}\n\n",
    "data: [DONE]\n\n",
);

async fn serve_completions(headers: HeaderMap, Json(body): Json<Value>) -> Response {
    if headers.get("authorization").and_then(|v| v.to_str().ok()) != Some("Bearer secret") {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    if body["stream"] == json!(true) {
        let bytes = STREAM.as_bytes();
        let chunks: Vec<Result<Vec<u8>, std::io::Error>> = bytes.chunks(7).map(|c| Ok(c.to_vec())).collect();
        return Response::builder()
            .header("content-type", "text/event-stream")
            .body(Body::from_stream(stream::iter(chunks)))
            .unwrap();
    }
    Json(json!({ "choices": [{ "message": { "content": "Greeting the world" } }] })).into_response()
}

async fn start_fake_vllm(api_key: Option<&str>) -> VllmClient {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let app = Router::new().route("/v1/chat/completions", post(serve_completions));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    VllmClient::new(&url, api_key, "test-model").unwrap()
}

fn build_prompt() -> Vec<PromptMessage> {
    vec![PromptMessage {
        role: PromptRole::User,
        text: "Hi".into(),
    }]
}

#[tokio::test]
async fn streams_reasoning_and_text_split_across_network_chunks() {
    let deltas: Vec<Delta> = start_fake_vllm(Some("secret"))
        .await
        .stream(build_prompt())
        .await
        .unwrap()
        .map(Result::unwrap)
        .collect()
        .await;

    assert_eq!(
        deltas,
        [
            Delta::Think("Thinking ".into()),
            Delta::Think("done.".into()),
            Delta::Text("Ahoj, ".into()),
            Delta::Text("světe!".into()),
        ]
    );
}

#[tokio::test]
async fn completes_without_streaming() {
    let title = start_fake_vllm(Some("secret"))
        .await
        .complete(build_prompt())
        .await
        .unwrap();
    assert_eq!(title, "Greeting the world");
}

#[tokio::test]
async fn a_rejected_request_is_an_error() {
    assert!(start_fake_vllm(None).await.stream(build_prompt()).await.is_err());
}
