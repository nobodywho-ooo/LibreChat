//! HTTP endpoints, session resolution and the Postgres repositories for user-management.

mod endpoints;
mod repositories;
mod session;

pub use endpoints::router;
pub use repositories::PgUsers;
pub use session::resolve_actor;

pub type Service = user_management_application::UserManagement<PgUsers>;

pub fn service() -> Service {
    Service::new(PgUsers)
}
