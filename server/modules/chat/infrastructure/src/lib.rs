//! Postgres repositories, the vLLM client, running turns (the in-memory
//! registry of generations and the wire frames the client streams), the
//! per-user event stream, and the HTTP endpoints.

mod chat;
mod endpoints;
mod feedback_json;
pub mod frames;
mod generation;
mod generations;
mod lock;
mod project_endpoints;
mod project_json;
mod repositories;
mod user_events;
mod vllm;

pub use chat::{Chat, Conversations, Feedbacks, Projects, Runner, Turns};
pub use endpoints::ChatEndpoints;
pub use generation::TurnRunner;
pub use generations::{AlreadyGenerating, Generation, Generations};
pub use repositories::{
    PgConversationRepository, PgMessageFeedbackRepository, PgMessageRepository, PgProjectRepository,
};
pub use user_events::{UserEvent, UserEvents};
pub use vllm::VllmClient;
