//! Clients for the systems outside our process that the application ports name: the
//! language model, web search, the project sandbox that runs code and the user's OneDrive.

mod code_sandbox;
mod no_harness_runtime;
mod oauth_tokens;
mod onedrive;
mod vllm;
mod web_search;

pub use code_sandbox::EngineCodeSandbox;
pub use no_harness_runtime::NoHarnessRuntime;
pub use oauth_tokens::{OAuthProvider, OAuthTokens, TokenError, TokenRejection};
pub use onedrive::GraphOneDrive;
pub use vllm::VllmClient;
pub use web_search::WebSearchClient;
