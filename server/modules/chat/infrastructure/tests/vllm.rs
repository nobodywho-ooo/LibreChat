#![allow(clippy::unwrap_used)]

mod common;

use chat_application::{
    Delta, LanguageModel, LanguageModelError, ModelEvent, PromptMessage, RUN_BASH_TOOL, RUN_PYTHON_TOOL,
    ToolDefinition, WEB_SEARCH_TOOL,
};
use chat_domain::{ToolCall, ToolRequest};
use chat_infrastructure::VllmClient;
use futures::StreamExt;
use serde_json::json;

use common::fake_vllm::{FakeVllm, TEXT_REPLY, TITLE, TOOL_CALL_REPLY, UNKNOWN_TOOL_REPLY};

async fn collect_events(
    client: &VllmClient,
    prompt: Vec<PromptMessage>,
    tools: &[ToolDefinition],
) -> Vec<Result<ModelEvent, LanguageModelError>> {
    client.stream(prompt, tools).await.unwrap().collect().await
}

fn ask(text: &str) -> Vec<PromptMessage> {
    vec![PromptMessage::User(text.into())]
}

fn search_for(id: &str, query: &str) -> ToolCall {
    ToolCall {
        id: id.into(),
        request: ToolRequest::WebSearch { query: query.into() },
    }
}

#[tokio::test]
async fn streams_reasoning_and_text_split_across_network_chunks() {
    let vllm = FakeVllm::start(Some("secret"), TEXT_REPLY).await;
    let events = collect_events(&vllm.connect(Some("secret")), ask("Hi"), &[]).await;

    assert_eq!(
        events.into_iter().map(Result::unwrap).collect::<Vec<_>>(),
        [
            ModelEvent::Delta(Delta::Think("Thinking ".into())),
            ModelEvent::Delta(Delta::Think("done.".into())),
            ModelEvent::Delta(Delta::Text("Ahoj, ".into())),
            ModelEvent::Delta(Delta::Text("světe!".into())),
        ]
    );
}

#[tokio::test]
async fn a_request_without_tools_sends_no_tools() {
    let vllm = FakeVllm::start(Some("secret"), TEXT_REPLY).await;
    collect_events(&vllm.connect(Some("secret")), ask("Hi"), &[]).await;

    assert!(vllm.take_last_reply_request().get("tools").is_none());
}

#[tokio::test]
async fn tool_calls_streamed_in_pieces_arrive_whole_after_the_text() {
    let vllm = FakeVllm::start(Some("secret"), TOOL_CALL_REPLY).await;
    let events = collect_events(&vllm.connect(Some("secret")), ask("Hi"), &[WEB_SEARCH_TOOL]).await;

    assert_eq!(
        events.into_iter().map(Result::unwrap).collect::<Vec<_>>(),
        [
            ModelEvent::Delta(Delta::Text("Let me look.".into())),
            ModelEvent::ToolCall(search_for("call_1", "Prague castle")),
            ModelEvent::ToolCall(search_for("call_2", "Brno")),
        ]
    );
    assert_eq!(
        vllm.take_last_reply_request()["tools"],
        json!([{
            "type": "function",
            "function": {
                "name": "web_search",
                "description": WEB_SEARCH_TOOL.description,
                "parameters": {
                    "type": "object",
                    "properties": {
                        "query": { "type": "string", "description": "What to search for." },
                    },
                    "required": ["query"],
                },
            },
        }])
    );
}

#[tokio::test]
async fn a_call_to_an_unknown_tool_is_an_error() {
    let vllm = FakeVllm::start(Some("secret"), UNKNOWN_TOOL_REPLY).await;
    let events = collect_events(&vllm.connect(Some("secret")), ask("Hi"), &[WEB_SEARCH_TOOL]).await;

    assert!(matches!(events.as_slice(), [Err(_)]));
}

#[tokio::test]
async fn tool_calls_and_their_results_are_sent_back_to_the_model() {
    let vllm = FakeVllm::start(Some("secret"), TEXT_REPLY).await;
    let prompt = vec![
        PromptMessage::User("Hi".into()),
        PromptMessage::Assistant {
            text: "Let me look.".into(),
            tool_calls: vec![search_for("call_1", "Prague castle")],
        },
        PromptMessage::ToolResult {
            call_id: "call_1".into(),
            content: "Prague Castle is a castle complex.".into(),
        },
    ];
    collect_events(&vllm.connect(Some("secret")), prompt, &[WEB_SEARCH_TOOL]).await;

    let messages = &vllm.take_last_reply_request()["messages"];
    assert_eq!(
        messages[1],
        json!({
            "role": "assistant",
            "content": "Let me look.",
            "tool_calls": [{
                "id": "call_1",
                "type": "function",
                "function": { "name": "web_search", "arguments": "{\"query\":\"Prague castle\"}" },
            }],
        })
    );
    assert_eq!(
        messages[2],
        json!({ "role": "tool", "tool_call_id": "call_1", "content": "Prague Castle is a castle complex." })
    );
}

#[tokio::test]
async fn completes_without_streaming() {
    let vllm = FakeVllm::start(Some("secret"), TEXT_REPLY).await;
    let title = vllm.connect(Some("secret")).complete(ask("Hi")).await.unwrap();
    assert_eq!(title, TITLE);
}

#[tokio::test]
async fn a_rejected_request_is_an_error() {
    let vllm = FakeVllm::start(Some("secret"), TEXT_REPLY).await;
    assert!(vllm.connect(None).stream(ask("Hi"), &[]).await.is_err());
}

#[tokio::test]
async fn a_python_call_arrives_with_its_code() {
    let reply = concat!(
        "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",",
        "\"function\":{\"name\":\"run_python\",\"arguments\":\"{\\\"code\\\":\\\"print(1)\\\"}\"}}]}}]}\n\n",
        "data: [DONE]\n\n",
    );
    let vllm = FakeVllm::start(None, reply).await;
    let events = collect_events(&vllm.connect(None), ask("Hi"), &[RUN_PYTHON_TOOL]).await;

    assert_eq!(
        events.into_iter().map(Result::unwrap).collect::<Vec<_>>(),
        [ModelEvent::ToolCall(ToolCall {
            id: "call_1".into(),
            request: ToolRequest::RunPython {
                code: "print(1)".into()
            },
        })]
    );
}

#[tokio::test]
async fn a_bash_call_arrives_with_its_command() {
    let reply = concat!(
        "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",",
        "\"function\":{\"name\":\"run_bash\",\"arguments\":\"{\\\"command\\\":\\\"ls\\\"}\"}}]}}]}\n\n",
        "data: [DONE]\n\n",
    );
    let vllm = FakeVllm::start(None, reply).await;
    let events = collect_events(&vllm.connect(None), ask("Hi"), &[RUN_BASH_TOOL]).await;

    assert_eq!(
        events.into_iter().map(Result::unwrap).collect::<Vec<_>>(),
        [ModelEvent::ToolCall(ToolCall {
            id: "call_1".into(),
            request: ToolRequest::RunBash { command: "ls".into() },
        })]
    );
}
