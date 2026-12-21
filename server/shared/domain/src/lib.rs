//! Domain types several modules need (ids, `Actor`, `Role`, project roles, what happens
//! to a project's conversations when it is deleted, the events other modules publish to
//! the audit log). No business logic, no I/O dependencies.

mod actor;
mod audit;
mod conversation;
mod project;

pub use actor::{Actor, Role, UnknownRole, UserId};
pub use audit::{AuditEvent, ProjectChange};
pub use conversation::ConversationId;
pub use project::{ConversationsOnProjectDelete, ProjectId, ProjectRole};
