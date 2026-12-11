//! Conversations between users and a model: who takes part, the message tree,
//! and how a streamed reply becomes a message. Projects group conversations
//! under shared instructions and members.

mod conversation;
mod feedback;
mod ids;
mod message;
mod policy;
mod project;
mod project_details;
mod reply;
mod text;
mod thread;
mod title;
mod tool;
mod web_search;

pub use conversation::Conversation;
pub use feedback::{Feedback, FeedbackError, FeedbackTag, Rating};
pub use ids::{ConversationId, MessageId, ProjectId};
pub use message::{Author, ContentPart, Message, MessageStatus};
pub use policy::{ConversationPolicy, ProjectPolicy};
pub use project::{ConversationsOnProjectDelete, Project, ProjectRole, StaleProjectVersion};
pub use project_details::{ProjectDescription, ProjectDetailsError, ProjectInstructions, ProjectName};
pub use reply::{PartIndex, Reply};
pub use text::{MessageText, MessageTextError};
pub use thread::{Thread, UnknownParent};
pub use title::{Title, TitleError};
pub use tool::{PendingToolCall, Tool, ToolCall, ToolCallPart, ToolOutcome, ToolOutput, ToolRequest};
pub use web_search::WebSource;
