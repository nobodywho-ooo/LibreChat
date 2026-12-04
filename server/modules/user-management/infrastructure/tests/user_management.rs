#![allow(clippy::unwrap_used)]

use shared_application::Db;
use shared_domain::{Actor, Role, UserId};
use user_management_application::{GetCurrentUserError, ProvisionUserError, Resolution, ResolveUserError};
use user_management_domain::IdentityId;
use user_management_infrastructure::Service;

fn generate_identity_id() -> IdentityId {
    IdentityId(UserId::new().0)
}

#[sqlx::test(migrations = "../../../migrations")]
async fn returns_the_actors_own_user(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let mut tx = db.write(Actor::System).await.unwrap();
    let user = Service::default()
        .provision_user(&mut tx, generate_identity_id())
        .await
        .unwrap();
    tx.commit(()).await.unwrap().into_inner();

    let mut tx = db
        .read(Actor::User {
            id: user.id,
            role: user.role,
        })
        .await
        .unwrap();
    assert_eq!(Service::default().get_current_user(&mut tx).await.unwrap(), user);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn system_actor_has_no_user(pool: sqlx::PgPool) {
    let mut tx = Db::from_pool(pool).read(Actor::System).await.unwrap();
    let result = Service::default().get_current_user(&mut tx).await;
    assert!(matches!(result, Err(GetCurrentUserError::NotFound)));
}

#[sqlx::test(migrations = "../../../migrations")]
async fn asks_for_provisioning_until_the_user_exists(pool: sqlx::PgPool) {
    let mut tx = Db::from_pool(pool).write(Actor::System).await.unwrap();
    let identity = generate_identity_id();

    let missing = Service::default().resolve_user(&mut tx, identity).await.unwrap();
    assert!(matches!(missing, Resolution::ProvisioningNeeded));

    Service::default()
        .provision_user(&mut tx, identity)
        .await
        .unwrap();
    let existing = Service::default().resolve_user(&mut tx, identity).await.unwrap();
    assert!(matches!(existing, Resolution::Existing(_)));
}

#[sqlx::test(migrations = "../../../migrations")]
async fn users_cannot_resolve_identities(pool: sqlx::PgPool) {
    let actor = Actor::User {
        id: UserId::new(),
        role: Role::Admin,
    };
    let mut tx = Db::from_pool(pool).read(actor).await.unwrap();
    let result = Service::default()
        .resolve_user(&mut tx, generate_identity_id())
        .await;
    assert!(matches!(result, Err(ResolveUserError::Forbidden)));
}

#[sqlx::test(migrations = "../../../migrations")]
async fn returns_the_existing_user_for_a_known_identity(pool: sqlx::PgPool) {
    let mut tx = Db::from_pool(pool).write(Actor::System).await.unwrap();
    let identity = generate_identity_id();
    let first = Service::default()
        .provision_user(&mut tx, identity)
        .await
        .unwrap();
    let second = Service::default()
        .provision_user(&mut tx, identity)
        .await
        .unwrap();
    assert_eq!(first, second);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn users_cannot_provision(pool: sqlx::PgPool) {
    let actor = Actor::User {
        id: UserId::new(),
        role: Role::Admin,
    };
    let mut tx = Db::from_pool(pool).write(actor).await.unwrap();
    let result = Service::default()
        .provision_user(&mut tx, generate_identity_id())
        .await;
    assert!(matches!(result, Err(ProvisionUserError::Forbidden)));
}
