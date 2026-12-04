//! HTTP endpoints, session resolution and the Postgres repositories for user-management.

mod endpoints;
mod repositories;
mod session;

pub use endpoints::UserEndpoints;
pub use repositories::PgUserRepository;
pub use session::SessionResolver;

pub type Service = user_management_application::UserService<PgUserRepository>;
