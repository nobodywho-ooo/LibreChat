use std::future::Future;

use shared_application::{DbError, Tx};
use shared_domain::UserId;
use user_management_domain::{IdentityId, User};

use crate::{UserListQuery, UserListView};

pub trait UserRepository: Send + Sync {
    fn find(&self, tx: &mut Tx, id: UserId) -> impl Future<Output = Result<Option<User>, DbError>> + Send;

    fn find_by_identity(
        &self,
        tx: &mut Tx,
        identity_id: IdentityId,
    ) -> impl Future<Output = Result<Option<User>, DbError>> + Send;

    fn insert_or_get_for_update(
        &self,
        tx: &mut Tx,
        user: User,
    ) -> impl Future<Output = Result<User, DbError>> + Send;

    fn list(
        &self,
        tx: &mut Tx,
        query: &UserListQuery,
    ) -> impl Future<Output = Result<UserListView, DbError>> + Send;

    fn save_profile(&self, tx: &mut Tx, user: &User) -> impl Future<Output = Result<(), DbError>> + Send;
}
