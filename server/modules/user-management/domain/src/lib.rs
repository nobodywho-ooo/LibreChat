//! Users and their link to a Kratos identity. Kratos owns credentials and the
//! identity traits; we own the user id and role.

mod policy;
mod user;

pub use policy::UserPolicy;
pub use user::{IdentityId, User};
