use shared_application::{Committed, Db};
use shared_domain::Actor;
use shared_infrastructure::ApiError;
use shared_infrastructure::kratos::Identity;
use user_management_application::{Resolution, ResolveUserError, SyncUserError};
use user_management_domain::{IdentityId, Profile};

use crate::Service;

pub struct SessionResolver;

impl SessionResolver {
    pub async fn resolve_actor(
        db: &Db,
        user_management: &Service,
        identity: &Identity,
    ) -> Result<Committed<Actor>, ApiError> {
        let identity_id = IdentityId(identity.id);
        let profile = Profile {
            email: identity.traits.email.clone(),
            name: identity.traits.name.clone(),
        };

        let mut tx = db.read(Actor::System).await?;
        let resolution = user_management
            .resolve_user(&mut tx, identity_id, &profile)
            .await
            .map_err(|err| match err {
                ResolveUserError::Forbidden => ApiError::Forbidden,
                ResolveUserError::Database(err) => err.into(),
            })?;
        if let Resolution::Existing(user) = resolution {
            return Ok(tx.commit(user.to_actor()).await?);
        }
        drop(tx);

        let mut tx = db.write(Actor::System).await?;
        let user = user_management
            .sync_user(&mut tx, identity_id, profile)
            .await
            .map_err(|err| match err {
                SyncUserError::Forbidden => ApiError::Forbidden,
                SyncUserError::Database(err) => err.into(),
            })?;
        Ok(tx.commit(user.to_actor()).await?)
    }
}
