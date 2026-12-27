use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use chat_infrastructure::VllmClient;
use futures::stream;
use serde_json::{Value, json};

pub const TEXT_REPLY: &str = concat!(
    "data: {\"choices\":[{\"delta\":{\"role\":\"assistant\"}}]}\n\n",
    "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"Thinking \"}}]}\n\n",
    "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"done.\"}}]}\n\n",
    "data: {\"choices\":[{\"delta\":{\"content\":\"Ahoj, \"}}]}\n\n",
    "data: {\"choices\":[{\"delta\":{\"content\":\"světe!\"}}]}\n\n",
    "data: [DONE]\n\n",
);

pub const TOOL_CALL_REPLY: &str = concat!(
    "data: {\"choices\":[{\"delta\":{\"content\":\"Let me look.\"}}]}\n\n",
    "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"type\":\"function\",",
    "\"function\":{\"name\":\"web_search\",\"arguments\":\"\"}}]}}]}\n\n",
    "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"{\\\"query\\\": \"}}]}}]}\n\n",
    "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"\\\"Prague castle\\\"}\"}}]}}]}\n\n",
    "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":1,\"id\":\"call_2\",",
    "\"function\":{\"name\":\"web_search\",\"arguments\":\"{\\\"query\\\": \\\"Brno\\\"}\"}}]}}]}\n\n",
    "data: [DONE]\n\n",
);

pub const UNKNOWN_TOOL_REPLY: &str = concat!(
    "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",",
    "\"function\":{\"name\":\"delete_everything\",\"arguments\":\"{}\"}}]}}]}\n\n",
    "data: [DONE]\n\n",
);

pub const TITLE: &str = "Greeting";

#[derive(Clone)]
struct FakeVllmState {
    api_key: Option<&'static str>,
    reply: &'static str,
    last_reply_request: Arc<Mutex<Option<Value>>>,
    last_completion_request: Arc<Mutex<Option<Value>>>,
}

pub struct FakeVllm {
    url: String,
    last_reply_request: Arc<Mutex<Option<Value>>>,
    last_completion_request: Arc<Mutex<Option<Value>>>,
}

impl FakeVllm {
    pub async fn start(api_key: Option<&'static str>, reply: &'static str) -> Self {
        let last_reply_request = Arc::new(Mutex::new(None));
        let last_completion_request = Arc::new(Mutex::new(None));
        let state = FakeVllmState {
            api_key,
            reply,
            last_reply_request: last_reply_request.clone(),
            last_completion_request: last_completion_request.clone(),
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let app = Router::new()
            .route("/v1/chat/completions", post(Self::serve_completions))
            .with_state(state);
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self {
            url,
            last_reply_request,
            last_completion_request,
        }
    }

    pub fn connect(&self, api_key: Option<&str>) -> VllmClient {
        VllmClient::new(&self.url, api_key, "test-model").unwrap()
    }

    pub fn take_last_completion_request(&self) -> Value {
        self.last_completion_request.lock().unwrap().take().unwrap()
    }

    pub fn take_last_reply_request(&self) -> Value {
        self.last_reply_request.lock().unwrap().take().unwrap()
    }

    async fn serve_completions(
        State(state): State<FakeVllmState>,
        headers: HeaderMap,
        Json(body): Json<Value>,
    ) -> Response {
        if let Some(key) = state.api_key {
            let expected = format!("Bearer {key}");
            if headers.get("authorization").and_then(|v| v.to_str().ok()) != Some(expected.as_str()) {
                return StatusCode::UNAUTHORIZED.into_response();
            }
        }
        if body["stream"] != json!(true) {
            *state.last_completion_request.lock().unwrap() = Some(body);
            return Json(json!({ "choices": [{ "message": { "content": TITLE } }] })).into_response();
        }
        *state.last_reply_request.lock().unwrap() = Some(body);
        Self::respond_in_pieces(state.reply)
    }

    fn respond_in_pieces(reply: &'static str) -> Response {
        let pieces: Vec<Result<Vec<u8>, std::io::Error>> = reply
            .as_bytes()
            .chunks(7)
            .map(|piece| Ok(piece.to_vec()))
            .collect();
        Response::builder()
            .header("content-type", "text/event-stream")
            .body(Body::from_stream(stream::iter(pieces)))
            .unwrap()
    }
}
