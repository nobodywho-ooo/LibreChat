//! Everything the LibreChat client sends or receives: request bodies, messages and
//! conversations, and the frames of a live reply.

mod conversations;
mod feedback;
mod frames;
mod messages;
mod tools;

pub(crate) use conversations::ConversationSerializer;
pub(crate) use feedback::FeedbackSerializer;
pub use frames::{Frame, FrameEvent};
pub(crate) use messages::MessageSerializer;
pub(crate) use tools::ToolSerializer;

const ENDPOINT: &str = "vllm";
