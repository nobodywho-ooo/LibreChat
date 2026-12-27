//! Conversations between users and a model: who takes part, the message tree,
//! and how a streamed reply becomes a message.

mod conversation;
mod drive;
mod feedback;
mod harness;
mod harness_run;
mod ids;
mod message;
mod policy;
mod reply;
mod skill;
mod text;
mod thread;
mod title;
mod tool;
mod web_search;

pub use conversation::{Conversation, JoinOutcome, ProjectAccess};
pub use drive::{DriveItem, DriveListing, DriveUnavailable};
pub use feedback::{Feedback, FeedbackError, FeedbackTag, Rating};
pub use harness::{
    HarnessEntry, HarnessOutput, HarnessRequest, HarnessResult, HarnessRunId, HarnessSpec, HarnessState,
    HarnessStatus, InvalidHarnessEntry,
};
pub use harness_run::{
    HarnessCall, HarnessCallKind, HarnessMessage, HarnessMessageKind, HarnessRun, HarnessRunError,
    HarnessRunParts, ProgressOutcome,
};
pub use ids::MessageId;
pub use message::{Author, ContentPart, Message, MessageStatus};
pub use policy::ConversationPolicy;
pub use reply::{PartIndex, Reply};
pub use shared_domain::ConversationId;
pub use skill::{Skill, SkillError};
pub use text::{MessageText, MessageTextError};
pub use thread::{Thread, UnknownParent};
pub use title::{Title, TitleError};
pub use tool::{
    CodeRun, OneDriveOutput, OneDriveRequest, PendingToolCall, RunBashRequest, SubagentRequest, Tool,
    ToolCall, ToolCallPart, ToolOutcome, ToolOutput, ToolRequest, WebSearchRequest,
};
pub use web_search::WebSource;
