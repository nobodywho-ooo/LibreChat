//! Domain types several modules need (ids, `Actor`, `Role`). No business
//! logic, no I/O dependencies.

mod actor;

pub use actor::{Actor, Role, UnknownRole, UserId};
