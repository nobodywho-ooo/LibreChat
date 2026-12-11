//! Clients for the systems outside our process that the application ports name: the
//! language model and web search.

mod vllm;
mod web_search;

pub use vllm::VllmClient;
pub use web_search::WebSearchClient;
