//! User-management services and the ports they call. Services run in the
//! caller's transaction; they never open or commit one.

mod ports;
mod services;

pub use ports::UserRepository;
pub use services::{GetCurrentUserError, ProvisionUserError, Resolution, ResolveUserError, UserService};
