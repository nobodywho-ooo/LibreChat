//! Clients for the systems outside our process that the application ports name: the
//! language model, web search, the project sandbox that runs code, the user's OneDrive and the
//! harnesses that run in project sandboxes.

mod code_sandbox;
mod oauth_tokens;
mod onedrive;
mod sandbox_harness;
mod skill_catalog;
mod vllm;
mod web_search;

pub use code_sandbox::EngineCodeSandbox;
pub use oauth_tokens::{OAuthProvider, OAuthTokens, TokenError, TokenRejection};
pub use onedrive::GraphOneDrive;
pub use sandbox_harness::{HarnessSettings, SandboxHarnessRuntime};
pub use skill_catalog::FsSkillCatalog;
pub(crate) use vllm::ToolCallParser;
pub use vllm::VllmClient;
pub use web_search::WebSearchClient;
