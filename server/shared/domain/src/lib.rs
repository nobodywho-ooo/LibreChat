//! Domain types several modules need (ids, `Actor`, `Role`, what happens to a
//! project's conversations when it is deleted). No business
//! logic, no I/O dependencies.

mod actor;
mod project;

pub use actor::{Actor, Role, UnknownRole, UserId};
pub use project::{ConversationsOnProjectDelete, ProjectId};
