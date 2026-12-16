//! Clients for the systems outside our process that the application ports name: the
//! language model, web search and the project sandbox that runs code.

mod code_sandbox;
mod vllm;
mod web_search;

pub use code_sandbox::EngineCodeSandbox;
pub use vllm::VllmClient;
pub use web_search::WebSearchClient;
