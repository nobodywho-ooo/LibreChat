use shared_application::{DbError, Tx};
use user_management_domain::{IdentityId, User, UserPolicy};

use crate::UserRepository;

#[derive(Clone, Default)]
pub struct UserService<U: UserRepository> {
    users: U,
}

/// Outcome of resolving a session's identity.
#[derive(Debug)]
pub enum Resolution {
    Existing(User),
    /// First sign-in: the caller runs `provision_user` in a write transaction.
    ProvisioningNeeded,
}

#[derive(Debug, thiserror::Error)]
pub enum GetCurrentUserError {
    #[error("not found")]
    NotFound,
    #[error(transparent)]
    Database(#[from] DbError),
}

#[derive(Debug, thiserror::Error)]
pub enum ResolveUserError {
    #[error("forbidden")]
    Forbidden,
    #[error(transparent)]
    Database(#[from] DbError),
}

#[derive(Debug, thiserror::Error)]
pub enum ProvisionUserError {
    #[error("forbidden")]
    Forbidden,
    #[error(transparent)]
    Database(#[from] DbError),
}

impl<U: UserRepository> UserService<U> {
    pub fn new(users: U) -> Self {
        Self { users }
    }

    pub async fn get_current_user(&self, tx: &mut Tx) -> Result<User, GetCurrentUserError> {
        let Some(id) = tx.actor().user_id() else {
            return Err(GetCurrentUserError::NotFound);
        };
        self.users
            .find(tx, id)
            .await?
            .ok_or(GetCurrentUserError::NotFound)
    }

    pub async fn resolve_user(
        &self,
        tx: &mut Tx,
        identity_id: IdentityId,
    ) -> Result<Resolution, ResolveUserError> {
        if !UserPolicy::can_map_identities(tx.actor()) {
            return Err(ResolveUserError::Forbidden);
        }
        Ok(match self.users.find_by_identity(tx, identity_id).await? {
            Some(user) => Resolution::Existing(user),
            None => Resolution::ProvisioningNeeded,
        })
    }

    pub async fn provision_user(
        &self,
        tx: &mut Tx,
        identity_id: IdentityId,
    ) -> Result<User, ProvisionUserError> {
        if !UserPolicy::can_map_identities(tx.actor()) {
            return Err(ProvisionUserError::Forbidden);
        }
        Ok(self.users.insert_or_get(tx, User::new(identity_id)).await?)
    }
}
