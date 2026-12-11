//! Postgres repositories, the clients for external systems, running turns (the in-memory
//! registry of generations and the per-user event stream), the JSON the LibreChat client
//! speaks, and the HTTP endpoints.

mod chat;
mod endpoints;
mod external;
mod generation;
mod generations;
mod lock;
mod project_endpoints;
mod project_json;
mod repositories;
mod serializers;
mod user_events;

pub use chat::{Chat, ChatTurnPorts, Conversations, Feedbacks, Projects, Runner, Turns};
pub use endpoints::ChatEndpoints;
pub use external::{VllmClient, WebSearchClient};
pub use generation::TurnRunner;
pub use generations::{AlreadyGenerating, Generation, Generations};
pub use repositories::{
    PgConversationRepository, PgMessageFeedbackRepository, PgMessageRepository, PgProjectRepository,
};
pub use serializers::{Frame, FrameEvent};
pub use user_events::{UserEvent, UserEvents};
