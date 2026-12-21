#![allow(clippy::unwrap_used)]

use shared_application::Db;
use shared_domain::{Actor, Role, UserId};
use user_management_application::{
    GetCurrentUserError, ListUsersError, Resolution, ResolveUserError, SortDirection, SyncUserError,
    UserListQuery, UserSort,
};
use user_management_domain::{IdentityId, Profile};
use user_management_infrastructure::Service;

fn generate_identity_id() -> IdentityId {
    IdentityId(UserId::new().0)
}

fn describe(name: &str) -> Profile {
    Profile {
        email: format!("{}@example.com", name.to_lowercase()),
        name: name.to_owned(),
    }
}

#[sqlx::test(migrations = "../../../migrations")]
async fn returns_the_actors_own_user(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let mut tx = db.write(Actor::System).await.unwrap();
    let user = Service::default()
        .sync_user(&mut tx, generate_identity_id(), describe("Alice"))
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
async fn asks_for_a_sync_until_the_user_exists(pool: sqlx::PgPool) {
    let mut tx = Db::from_pool(pool).write(Actor::System).await.unwrap();
    let identity = generate_identity_id();

    let missing = Service::default()
        .resolve_user(&mut tx, identity, &describe("Alice"))
        .await
        .unwrap();
    assert!(matches!(missing, Resolution::SyncNeeded));

    Service::default()
        .sync_user(&mut tx, identity, describe("Alice"))
        .await
        .unwrap();
    let existing = Service::default()
        .resolve_user(&mut tx, identity, &describe("Alice"))
        .await
        .unwrap();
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
        .resolve_user(&mut tx, generate_identity_id(), &describe("Alice"))
        .await;
    assert!(matches!(result, Err(ResolveUserError::Forbidden)));
}

#[sqlx::test(migrations = "../../../migrations")]
async fn returns_the_existing_user_for_a_known_identity(pool: sqlx::PgPool) {
    let mut tx = Db::from_pool(pool).write(Actor::System).await.unwrap();
    let identity = generate_identity_id();
    let first = Service::default()
        .sync_user(&mut tx, identity, describe("Alice"))
        .await
        .unwrap();
    let second = Service::default()
        .sync_user(&mut tx, identity, describe("Alice"))
        .await
        .unwrap();
    assert_eq!(first, second);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn users_cannot_sync(pool: sqlx::PgPool) {
    let actor = Actor::User {
        id: UserId::new(),
        role: Role::Admin,
    };
    let mut tx = Db::from_pool(pool).write(actor).await.unwrap();
    let result = Service::default()
        .sync_user(&mut tx, generate_identity_id(), describe("Alice"))
        .await;
    assert!(matches!(result, Err(SyncUserError::Forbidden)));
}

#[sqlx::test(migrations = "../../../migrations")]
async fn a_changed_profile_is_synced_onto_the_same_user(pool: sqlx::PgPool) {
    let mut tx = Db::from_pool(pool).write(Actor::System).await.unwrap();
    let identity = generate_identity_id();
    let service = Service::default();
    let first = service
        .sync_user(&mut tx, identity, describe("Alice"))
        .await
        .unwrap();

    let renamed = describe("Alicia");
    let stale = service.resolve_user(&mut tx, identity, &renamed).await.unwrap();
    assert!(matches!(stale, Resolution::SyncNeeded));

    let synced = service
        .sync_user(&mut tx, identity, renamed.clone())
        .await
        .unwrap();
    assert_eq!(synced.id, first.id);
    assert_eq!(synced.profile, renamed);
    let current = service.resolve_user(&mut tx, identity, &renamed).await.unwrap();
    assert!(matches!(current, Resolution::Existing(user) if user.profile == renamed));
}

#[sqlx::test(migrations = "../../../migrations")]
async fn admins_list_users_with_search_sort_and_paging(pool: sqlx::PgPool) {
    let db = Db::from_pool(pool);
    let mut tx = db.write(Actor::System).await.unwrap();
    let mut users = Vec::new();
    for name in ["Carol", "alice", "Bob", "Al_ex"] {
        let user = Service::default()
            .sync_user(&mut tx, generate_identity_id(), describe(name))
            .await
            .unwrap();
        users.push(user);
    }
    tx.commit(()).await.unwrap().into_inner();
    let admin = Actor::User {
        id: users[0].id,
        role: Role::Admin,
    };
    let query = UserListQuery {
        search: None,
        role: None,
        sort: UserSort::Name,
        direction: SortDirection::Asc,
        limit: 2,
        offset: 1,
    };

    let mut tx = db.read(admin).await.unwrap();
    let page = Service::default().list_users(&mut tx, &query).await.unwrap();
    let names: Vec<_> = page.users.iter().map(|u| u.name.as_str()).collect();
    assert_eq!((names, page.total), (vec!["alice", "Bob"], 4));

    let search = UserListQuery {
        search: Some(" AL ".to_owned()),
        limit: 10,
        offset: 0,
        ..query.clone()
    };
    let page = Service::default().list_users(&mut tx, &search).await.unwrap();
    let names: Vec<_> = page.users.iter().map(|u| u.name.as_str()).collect();
    assert_eq!(names, vec!["Al_ex", "alice"]);

    let underscore = UserListQuery {
        search: Some("l_".to_owned()),
        ..search.clone()
    };
    let page = Service::default().list_users(&mut tx, &underscore).await.unwrap();
    assert_eq!(page.users.len(), 1);

    let admins = UserListQuery {
        role: Some(Role::Admin),
        ..search
    };
    let page = Service::default().list_users(&mut tx, &admins).await.unwrap();
    assert_eq!((page.users.len(), page.total), (0, 0));
    drop(tx);

    let mut tx = db
        .read(Actor::User {
            id: users[1].id,
            role: Role::User,
        })
        .await
        .unwrap();
    let forbidden = Service::default().list_users(&mut tx, &query).await;
    assert!(matches!(forbidden, Err(ListUsersError::Forbidden)));
}
