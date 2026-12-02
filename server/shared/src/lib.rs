//! Types several modules need (ids, `Actor`). No business logic, no I/O
//! dependencies: domain crates depend on this and nothing else.

mod actor;

pub use actor::{Actor, Role, UnknownRole, UserId};
