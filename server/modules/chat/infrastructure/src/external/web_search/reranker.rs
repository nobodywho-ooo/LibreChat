use std::sync::Arc;

use reqwest::header::AUTHORIZATION;
use serde::Deserialize;
use serde_json::json;

use super::RERANK_TIMEOUT;

// The on-prem vLLM reranker also serves under this name, because LibreChat hardcodes it.
const MODEL: &str = "jina-reranker-v2-base-multilingual";

#[derive(Clone)]
pub(super) struct JinaReranker {
    http: reqwest::Client,
    url: Arc<str>,
    api_key: Option<Arc<str>>,
}

#[derive(Deserialize)]
struct RerankResponse {
    results: Vec<RerankResult>,
}

#[derive(Deserialize)]
struct RerankResult {
    index: usize,
    relevance_score: f64,
}

impl JinaReranker {
    pub(super) fn new(http: reqwest::Client, url: &str, api_key: Option<&str>) -> Self {
        Self {
            http,
            url: url.into(),
            api_key: api_key.map(Into::into),
        }
    }

    pub(super) async fn rerank(
        &self,
        query: &str,
        documents: &[String],
        top_n: usize,
    ) -> Result<Vec<usize>, reqwest::Error> {
        if documents.is_empty() {
            return Ok(Vec::new());
        }
        let mut request = self.http.post(&*self.url).timeout(RERANK_TIMEOUT).json(&json!({
            "model": MODEL,
            "query": query,
            "documents": documents,
            "top_n": top_n,
            "return_documents": false,
        }));
        if let Some(key) = &self.api_key {
            request = request.header(AUTHORIZATION, format!("Bearer {key}"));
        }
        let mut response: RerankResponse = request.send().await?.error_for_status()?.json().await?;
        response
            .results
            .sort_by(|a, b| b.relevance_score.total_cmp(&a.relevance_score));
        Ok(response
            .results
            .into_iter()
            .map(|result| result.index)
            .filter(|&index| index < documents.len())
            .take(top_n)
            .collect())
    }
}
