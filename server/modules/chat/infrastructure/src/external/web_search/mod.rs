mod chunks;
mod firecrawl;
mod reranker;
mod serper;

use std::time::Duration;

use chat_application::{WebSearch, WebSearchError};
use chat_domain::WebSource;
use futures::future;
use shared_infrastructure::WebSearchConfig;

use chunks::ChunkSplitter;
use firecrawl::FirecrawlClient;
use reranker::JinaReranker;
use serper::{SerperClient, SerperResult};

const SOURCE_COUNT: usize = 5;
const HIGHLIGHTS_PER_SOURCE: usize = 5;
const SEARCH_TIMEOUT: Duration = Duration::from_secs(10);
const SCRAPE_TIMEOUT: Duration = Duration::from_secs(15);
const RERANK_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Clone)]
pub struct WebSearchClient {
    serper: SerperClient,
    scraper: Option<FirecrawlClient>,
    reranker: Option<JinaReranker>,
    splitter: ChunkSplitter,
    max_content_length: usize,
}

impl WebSearchClient {
    pub fn new(config: &WebSearchConfig) -> Result<Self, reqwest::Error> {
        let http = reqwest::Client::builder().build()?;
        Ok(Self {
            serper: SerperClient::new(http.clone(), &config.serper_api_url, &config.serper_api_key),
            scraper: config
                .firecrawl_api_url
                .as_deref()
                .map(|url| FirecrawlClient::new(http.clone(), url, config.firecrawl_api_key.as_deref())),
            reranker: config
                .jina_api_url
                .as_deref()
                .map(|url| JinaReranker::new(http.clone(), url, config.jina_api_key.as_deref())),
            splitter: ChunkSplitter::new(config.chunk_size, config.chunk_overlap),
            max_content_length: config.max_content_length,
        })
    }

    async fn build_source(&self, query: &str, result: SerperResult) -> WebSource {
        let highlights = match &self.scraper {
            Some(scraper) => match scraper.scrape(&result.link).await {
                Ok(Some(page)) => self.select_highlights(query, &page).await,
                Ok(None) => Vec::new(),
                Err(err) => {
                    tracing::warn!(url = %result.link, error = %err, "scraping a search result failed");
                    Vec::new()
                }
            },
            None => Vec::new(),
        };
        WebSource {
            title: result.title,
            url: result.link,
            snippet: result.snippet,
            highlights,
            published: result.date,
        }
    }

    async fn select_highlights(&self, query: &str, page: &str) -> Vec<String> {
        let page: String = page.chars().take(self.max_content_length).collect();
        let mut chunks = self.splitter.split(&page);
        if let Some(reranker) = &self.reranker {
            match reranker.rerank(query, &chunks, HIGHLIGHTS_PER_SOURCE).await {
                Ok(best) => {
                    return best
                        .into_iter()
                        .filter_map(|index| chunks.get(index).cloned())
                        .collect();
                }
                // Like LibreChat: an unreachable reranker degrades to the page's first chunks.
                Err(err) => tracing::warn!(error = %err, "reranking search highlights failed"),
            }
        }
        chunks.truncate(HIGHLIGHTS_PER_SOURCE);
        chunks
    }
}

impl WebSearch for WebSearchClient {
    async fn search(&self, query: &str) -> Result<Vec<WebSource>, WebSearchError> {
        let results = self
            .serper
            .search(query, SOURCE_COUNT)
            .await
            .map_err(|err| WebSearchError(err.to_string()))?;
        Ok(future::join_all(results.into_iter().map(|result| self.build_source(query, result))).await)
    }
}
