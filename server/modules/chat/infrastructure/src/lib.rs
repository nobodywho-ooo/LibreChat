//! Postgres repositories, the vLLM and web search clients, running turns (the in-memory
//! registry of generations and the wire frames the client streams), the
//! per-user event stream, and the HTTP endpoints.

mod chat;
mod endpoints;
mod feedback_json;
pub mod frames;
mod generation;
mod generations;
mod lock;
mod repositories;
mod user_events;
mod vllm;
mod web_search;

pub use chat::{Chat, ChatTurnPorts, Conversations, Feedbacks, Runner, Turns};
pub use endpoints::ChatEndpoints;
pub use generation::TurnRunner;
pub use generations::{AlreadyGenerating, Generation, Generations};
pub use repositories::{PgConversationRepository, PgMessageFeedbackRepository, PgMessageRepository};
pub use user_events::{UserEvent, UserEvents};
pub use vllm::VllmClient;
pub use web_search::WebSearchClient;
