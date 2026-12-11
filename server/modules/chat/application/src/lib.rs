//! Chat services and the ports they call. Services run in the caller's
//! transaction, except the turn steps that call the model, which run between
//! transactions.

mod ports;
mod services;
mod views;

pub use ports::{
    ConversationRepository, Delta, InsertProjectOutcome, LanguageModel, LanguageModelError,
    MessageFeedbackRepository, MessageRepository, ModelEvent, ModelEventStream, ProjectRepository,
    PromptMessage, ToolDefinition, ToolParameter, TurnPorts, UpdateProjectOutcome, WebSearch, WebSearchError,
};
pub use services::*;
pub use views::{
    ConversationCursor, ConversationView, MessageView, ProjectCursor, ProjectMemberView, ProjectSummaryView,
    ProjectView,
};
