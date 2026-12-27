use std::sync::Arc;

use serde::Deserialize;
use serde_json::json;

use super::SEARCH_TIMEOUT;

#[derive(Clone)]
pub(super) struct SerperClient {
    http: reqwest::Client,
    search_url: Arc<str>,
    api_key: Arc<str>,
}

#[derive(Deserialize)]
struct SerperResponse {
    #[serde(default)]
    organic: Vec<SerperResult>,
}

#[derive(Deserialize)]
pub(super) struct SerperResult {
    pub(super) title: String,
    pub(super) link: String,
    #[serde(default)]
    pub(super) snippet: String,
    pub(super) date: Option<String>,
}

impl SerperClient {
    pub(super) fn new(http: reqwest::Client, base_url: &str, api_key: &str) -> Self {
        Self {
            http,
            search_url: format!("{}/search", base_url.trim_end_matches('/')).into(),
            api_key: api_key.into(),
        }
    }

    pub(super) async fn search(
        &self,
        query: &str,
        count: usize,
    ) -> Result<Vec<SerperResult>, reqwest::Error> {
        let response: SerperResponse = self
            .http
            .post(&*self.search_url)
            .header("X-API-KEY", &*self.api_key)
            .timeout(SEARCH_TIMEOUT)
            .json(&json!({ "q": query, "num": count }))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let mut results = response.organic;
        results.truncate(count);
        Ok(results)
    }
}
