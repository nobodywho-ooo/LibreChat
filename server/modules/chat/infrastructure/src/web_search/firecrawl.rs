use std::sync::Arc;

use reqwest::header::AUTHORIZATION;
use serde::Deserialize;
use serde_json::json;

use super::SCRAPE_TIMEOUT;

#[derive(Clone)]
pub(super) struct FirecrawlClient {
    http: reqwest::Client,
    scrape_url: Arc<str>,
    api_key: Option<Arc<str>>,
}

#[derive(Deserialize)]
struct ScrapeResponse {
    #[serde(default)]
    success: bool,
    data: Option<ScrapeData>,
}

#[derive(Deserialize)]
struct ScrapeData {
    markdown: Option<String>,
}

impl FirecrawlClient {
    pub(super) fn new(http: reqwest::Client, base_url: &str, api_key: Option<&str>) -> Self {
        Self {
            http,
            scrape_url: format!("{}/v2/scrape", base_url.trim_end_matches('/')).into(),
            api_key: api_key.map(Into::into),
        }
    }

    pub(super) async fn scrape(&self, url: &str) -> Result<Option<String>, reqwest::Error> {
        let mut request = self
            .http
            .post(&*self.scrape_url)
            .timeout(SCRAPE_TIMEOUT)
            .json(&json!({
                "url": url,
                "formats": ["markdown"],
                "onlyMainContent": true,
                "timeout": SCRAPE_TIMEOUT.as_millis(),
            }));
        if let Some(key) = &self.api_key {
            request = request.header(AUTHORIZATION, format!("Bearer {key}"));
        }
        let response: ScrapeResponse = request.send().await?.error_for_status()?.json().await?;
        Ok(response
            .data
            .filter(|_| response.success)
            .and_then(|data| data.markdown)
            .filter(|markdown| !markdown.trim().is_empty()))
    }
}
