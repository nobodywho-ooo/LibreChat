use shared_application::{DbError, Tx};
use user_management_domain::{IdentityId, Profile, ProfileUpdate, User, UserPolicy};

use crate::{UserListQuery, UserListView, UserRepository};

#[derive(Clone, Default)]
pub struct UserService<U: UserRepository> {
    users: U,
}

/// Outcome of resolving a session's identity.
#[derive(Debug)]
pub enum Resolution {
    Existing(User),
    /// First sign-in or a changed profile: the caller runs `sync_user` in a write transaction.
    SyncNeeded,
}

#[derive(Debug, thiserror::Error)]
pub enum GetCurrentUserError {
    #[error("not found")]
    NotFound,
    #[error(transparent)]
    Database(#[from] DbError),
}

#[derive(Debug, thiserror::Error)]
pub enum ListUsersError {
    #[error("forbidden")]
    Forbidden,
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
pub enum SyncUserError {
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

    pub async fn list_users(
        &self,
        tx: &mut Tx,
        query: &UserListQuery,
    ) -> Result<UserListView, ListUsersError> {
        if !UserPolicy::can_list_users(tx.actor()) {
            return Err(ListUsersError::Forbidden);
        }
        Ok(self.users.list(tx, query).await?)
    }

    pub async fn resolve_user(
        &self,
        tx: &mut Tx,
        identity_id: IdentityId,
        profile: &Profile,
    ) -> Result<Resolution, ResolveUserError> {
        if !UserPolicy::can_map_identities(tx.actor()) {
            return Err(ResolveUserError::Forbidden);
        }
        Ok(match self.users.find_by_identity(tx, identity_id).await? {
            Some(user) if user.profile == *profile => Resolution::Existing(user),
            _ => Resolution::SyncNeeded,
        })
    }

    pub async fn sync_user(
        &self,
        tx: &mut Tx,
        identity_id: IdentityId,
        profile: Profile,
    ) -> Result<User, SyncUserError> {
        if !UserPolicy::can_map_identities(tx.actor()) {
            return Err(SyncUserError::Forbidden);
        }
        let mut user = self
            .users
            .insert_or_get_for_update(tx, User::new(identity_id, profile.clone()))
            .await?;
        if user.update_profile(profile) == ProfileUpdate::Changed {
            self.users.save_profile(tx, &user).await?;
        }
        Ok(user)
    }
}
