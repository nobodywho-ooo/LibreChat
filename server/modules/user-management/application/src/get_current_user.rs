use platform::Tx;
use user_management_domain::User;

use crate::repository::Users;

#[derive(Debug, thiserror::Error)]
pub enum GetCurrentUserError {
    #[error("not found")]
    NotFound,
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}

/// The signed-in user's own record.
pub async fn get_current_user(tx: &mut Tx) -> Result<User, GetCurrentUserError> {
    let Some(id) = tx.actor().user_id() else {
        return Err(GetCurrentUserError::NotFound);
    };
    Users::new(tx)
        .find(id)
        .await?
        .ok_or(GetCurrentUserError::NotFound)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use platform::Db;
    use shared::Actor;

    use super::*;
    use crate::provision_user;
    use crate::test_support::identity;

    #[sqlx::test(migrations = "../../../migrations")]
    async fn returns_the_actors_own_user(pool: sqlx::PgPool) {
        let db = Db::from_pool(pool);
        let mut tx = db.write(Actor::System).await.unwrap();
        let user = provision_user(&mut tx, identity()).await.unwrap();
        tx.commit(()).await.unwrap().into_inner();

        let mut tx = db
            .read(Actor::User {
                id: user.id,
                role: user.role,
            })
            .await
            .unwrap();
        assert_eq!(get_current_user(&mut tx).await.unwrap(), user);
    }

    #[sqlx::test(migrations = "../../../migrations")]
    async fn system_actor_has_no_user(pool: sqlx::PgPool) {
        let mut tx = Db::from_pool(pool).read(Actor::System).await.unwrap();
        let result = get_current_user(&mut tx).await;
        assert!(matches!(result, Err(GetCurrentUserError::NotFound)));
    }
}
