#![allow(clippy::unwrap_used)]

use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use chat_application::WebSearch;
use chat_domain::WebSource;
use chat_infrastructure::WebSearchClient;
use serde_json::{Value, json};
use shared_infrastructure::WebSearchConfig;

const PAGE: &str = "Prague is the capital.\n\nIt has a castle.\n\nThe weather is mild.";

async fn serve_search(headers: HeaderMap, Json(body): Json<Value>) -> Response {
    if headers.get("x-api-key").and_then(|v| v.to_str().ok()) != Some("serper-key") {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    assert_eq!(body["q"], "prague castle");
    Json(json!({
        "organic": [
            { "title": "Prague", "link": "https://example.com/prague", "snippet": "Capital of Czechia", "date": "Apr 10, 2025" },
            { "title": "Broken", "link": "https://example.com/broken", "snippet": "Unreachable page" },
        ]
    }))
    .into_response()
}

async fn serve_scrape(Json(body): Json<Value>) -> Response {
    match body["url"].as_str() {
        Some("https://example.com/prague") => {
            Json(json!({ "success": true, "data": { "markdown": PAGE } })).into_response()
        }
        _ => StatusCode::BAD_GATEWAY.into_response(),
    }
}

async fn serve_rerank(Json(body): Json<Value>) -> Response {
    let documents = body["documents"].as_array().unwrap();
    let castle = documents
        .iter()
        .position(|d| d.as_str().unwrap().contains("castle"))
        .unwrap();
    Json(json!({
        "results": [
            { "index": 0, "relevance_score": 0.2 },
            { "index": castle, "relevance_score": 0.9 },
        ]
    }))
    .into_response()
}

async fn serve_failure() -> StatusCode {
    StatusCode::INTERNAL_SERVER_ERROR
}

async fn start_fake_services(rerank_works: bool) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let mut app = Router::new()
        .route("/search", post(serve_search))
        .route("/firecrawl/v2/scrape", post(serve_scrape));
    app = if rerank_works {
        app.route("/v1/rerank", post(serve_rerank))
    } else {
        app.route("/v1/rerank", post(serve_failure))
    };
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    url
}

fn build_config(url: &str, with_scraper: bool) -> WebSearchConfig {
    WebSearchConfig {
        serper_api_url: url.to_owned(),
        serper_api_key: "serper-key".into(),
        firecrawl_api_url: with_scraper.then(|| format!("{url}/firecrawl")),
        firecrawl_api_key: Some("self-hosted-no-auth".into()),
        jina_api_url: Some(format!("{url}/v1/rerank")),
        jina_api_key: None,
        max_content_length: 400_000,
        chunk_size: 25,
        chunk_overlap: 0,
    }
}

async fn search(config: &WebSearchConfig) -> Vec<WebSource> {
    WebSearchClient::new(config)
        .unwrap()
        .search("prague castle")
        .await
        .unwrap()
}

#[tokio::test]
async fn highlights_are_the_reranked_chunks_of_each_scraped_page() {
    let url = start_fake_services(true).await;
    let sources = search(&build_config(&url, true)).await;

    assert_eq!(
        sources,
        [
            WebSource {
                title: "Prague".into(),
                url: "https://example.com/prague".into(),
                snippet: "Capital of Czechia".into(),
                highlights: vec!["It has a castle.".into(), "Prague is the capital.".into()],
                published: Some("Apr 10, 2025".into()),
            },
            WebSource {
                title: "Broken".into(),
                url: "https://example.com/broken".into(),
                snippet: "Unreachable page".into(),
                highlights: vec![],
                published: None,
            },
        ]
    );
}

#[tokio::test]
async fn a_failing_reranker_falls_back_to_the_first_chunks() {
    let url = start_fake_services(false).await;
    let sources = search(&build_config(&url, true)).await;

    assert_eq!(
        sources[0].highlights,
        [
            "Prague is the capital.",
            "It has a castle.",
            "The weather is mild."
        ]
    );
}

#[tokio::test]
async fn without_a_scraper_sources_carry_only_the_snippet() {
    let url = start_fake_services(true).await;
    let sources = search(&build_config(&url, false)).await;

    assert_eq!(sources.len(), 2);
    assert!(sources.iter().all(|source| source.highlights.is_empty()));
}

#[tokio::test]
async fn a_rejected_search_is_an_error() {
    let url = start_fake_services(true).await;
    let config = WebSearchConfig {
        serper_api_key: "wrong".into(),
        ..build_config(&url, true)
    };
    assert!(
        WebSearchClient::new(&config)
            .unwrap()
            .search("prague castle")
            .await
            .is_err()
    );
}
