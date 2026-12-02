use platform::kratos::Identity;
use platform::{ApiError, Committed, Db};
use shared::Actor;
use user_management_application::{
    ProvisionUserError, Resolution, ResolveUserError, provision_user, resolve_user,
};
use user_management_domain::{IdentityId, User};

/// Maps a Kratos session's identity to our actor; called by the `CurrentActor`
/// extractor on every authenticated request. The common case is one read
/// transaction; first sign-in adds a write transaction.
pub async fn resolve_actor(db: &Db, identity: &Identity) -> Result<Committed<Actor>, ApiError> {
    let identity_id = IdentityId(identity.id);

    let mut tx = db.read(Actor::System).await?;
    let resolution = resolve_user(&mut tx, identity_id)
        .await
        .map_err(|err| match err {
            ResolveUserError::Forbidden => ApiError::Forbidden,
            ResolveUserError::Database(err) => err.into(),
        })?;
    if let Resolution::Existing(user) = resolution {
        return Ok(tx.commit(actor(&user)).await?);
    }
    drop(tx);

    let mut tx = db.write(Actor::System).await?;
    let user = provision_user(&mut tx, identity_id)
        .await
        .map_err(|err| match err {
            ProvisionUserError::Forbidden => ApiError::Forbidden,
            ProvisionUserError::Database(err) => err.into(),
        })?;
    Ok(tx.commit(actor(&user)).await?)
}

fn actor(user: &User) -> Actor {
    Actor::User {
        id: user.id,
        role: user.role,
    }
}
