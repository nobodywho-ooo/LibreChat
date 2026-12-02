//! User-management use cases, one per file. Each takes the acting `Actor` and
//! the caller's transaction; it never opens or commits one.

mod get_current_user;
mod provision_user;
mod repository;
mod resolve_user;

pub use get_current_user::{GetCurrentUserError, get_current_user};
pub use provision_user::{ProvisionUserError, provision_user};
pub use resolve_user::{Resolution, ResolveUserError, resolve_user};

#[cfg(test)]
mod test_support {
    use shared::UserId;
    use user_management_domain::IdentityId;

    pub fn identity() -> IdentityId {
        IdentityId(UserId::new().0)
    }
}
