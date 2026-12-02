use platform::Tx;
use user_management_domain::{IdentityId, User, policy};

use crate::repository::Users;

/// Outcome of resolving a session's identity.
#[derive(Debug)]
pub enum Resolution {
    Existing(User),
    /// First sign-in: the caller runs `provision_user` in a write transaction.
    ProvisioningNeeded,
}

#[derive(Debug, thiserror::Error)]
pub enum ResolveUserError {
    #[error("forbidden")]
    Forbidden,
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}

/// Session resolution, read side. Runs on every authenticated request, so it
/// only reads; the write is `provision_user`.
pub async fn resolve_user(tx: &mut Tx, identity_id: IdentityId) -> Result<Resolution, ResolveUserError> {
    if !policy::can_map_identities(tx.actor()) {
        return Err(ResolveUserError::Forbidden);
    }
    Ok(match Users::new(tx).find_by_identity(identity_id).await? {
        Some(user) => Resolution::Existing(user),
        None => Resolution::ProvisioningNeeded,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use platform::Db;
    use shared::{Actor, Role, UserId};

    use super::*;
    use crate::provision_user;
    use crate::test_support::identity;

    #[sqlx::test(migrations = "../../../migrations")]
    async fn asks_for_provisioning_until_the_user_exists(pool: sqlx::PgPool) {
        let mut tx = Db::from_pool(pool).write(Actor::System).await.unwrap();
        let identity = identity();

        let missing = resolve_user(&mut tx, identity).await.unwrap();
        assert!(matches!(missing, Resolution::ProvisioningNeeded));

        provision_user(&mut tx, identity).await.unwrap();
        let existing = resolve_user(&mut tx, identity).await.unwrap();
        assert!(matches!(existing, Resolution::Existing(_)));
    }

    #[sqlx::test(migrations = "../../../migrations")]
    async fn users_cannot_resolve_identities(pool: sqlx::PgPool) {
        let actor = Actor::User {
            id: UserId::new(),
            role: Role::Admin,
        };
        let mut tx = Db::from_pool(pool).read(actor).await.unwrap();
        let result = resolve_user(&mut tx, identity()).await;
        assert!(matches!(result, Err(ResolveUserError::Forbidden)));
    }
}
