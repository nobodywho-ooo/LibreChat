use platform::Tx;
use user_management_domain::{IdentityId, User, policy};

use crate::repository::Users;

#[derive(Debug, thiserror::Error)]
pub enum ProvisionUserError {
    #[error("forbidden")]
    Forbidden,
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}

/// Creates the user for an identity on first sign-in. If it already exists,
/// returns it unchanged.
pub async fn provision_user(tx: &mut Tx, identity_id: IdentityId) -> Result<User, ProvisionUserError> {
    if !policy::can_map_identities(tx.actor()) {
        return Err(ProvisionUserError::Forbidden);
    }
    Ok(Users::new(tx).insert_or_get(User::new(identity_id)).await?)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use platform::Db;
    use shared::{Actor, Role, UserId};

    use super::*;
    use crate::test_support::identity;

    #[sqlx::test(migrations = "../../../migrations")]
    async fn users_cannot_provision(pool: sqlx::PgPool) {
        let actor = Actor::User {
            id: UserId::new(),
            role: Role::Admin,
        };
        let mut tx = Db::from_pool(pool).write(actor).await.unwrap();
        let result = provision_user(&mut tx, identity()).await;
        assert!(matches!(result, Err(ProvisionUserError::Forbidden)));
    }
}
