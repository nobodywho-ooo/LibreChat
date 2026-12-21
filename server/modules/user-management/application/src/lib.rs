//! User-management services and the ports they call. Services run in the
//! caller's transaction; they never open or commit one.

mod ports;
mod services;
mod views;

pub use ports::UserRepository;
pub use services::{
    GetCurrentUserError, ListUsersError, Resolution, ResolveUserError, SyncUserError, UserService,
};
pub use views::{SortDirection, UserListItemView, UserListQuery, UserListView, UserSort};
