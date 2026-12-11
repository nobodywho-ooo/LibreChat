//! Users and their link to a Kratos identity. Kratos owns credentials and is the
//! source of email and name; we own the user id and role and keep a copy of the
//! email and name.

mod policy;
mod user;

pub use policy::UserPolicy;
pub use user::{IdentityId, Profile, ProfileUpdate, User};
