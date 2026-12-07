//! Conversations between users and a model: who takes part, the message tree,
//! and how a streamed reply becomes a message.

mod conversation;
mod feedback;
mod ids;
mod message;
mod policy;
mod reply;
mod text;
mod thread;
mod title;

pub use conversation::Conversation;
pub use feedback::{Feedback, FeedbackError, FeedbackTag, Rating};
pub use ids::{ConversationId, MessageId};
pub use message::{Author, ContentPart, Message, MessageStatus};
pub use policy::ConversationPolicy;
pub use reply::{PartIndex, Reply};
pub use text::{MessageText, MessageTextError};
pub use thread::{Thread, UnknownParent};
pub use title::{Title, TitleError};
