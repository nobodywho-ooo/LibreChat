use shared_application::{DbError, Tx};
use shared_domain::{Role, UserId};
use user_management_application::UserRepository;
use user_management_domain::{IdentityId, Profile, User};
use uuid::Uuid;

#[derive(Clone, Copy, Default)]
pub struct PgUserRepository;

struct UserRow {
    id: Uuid,
    identity_id: Uuid,
    role: String,
    email: String,
    name: String,
}

impl TryFrom<UserRow> for User {
    type Error = sqlx::Error;

    fn try_from(row: UserRow) -> Result<Self, Self::Error> {
        Ok(User {
            id: UserId(row.id),
            identity_id: IdentityId(row.identity_id),
            role: row
                .role
                .parse::<Role>()
                .map_err(|err| sqlx::Error::Decode(Box::new(err)))?,
            profile: Profile {
                email: row.email,
                name: row.name,
            },
        })
    }
}

impl UserRepository for PgUserRepository {
    async fn find(&self, tx: &mut Tx, id: UserId) -> Result<Option<User>, DbError> {
        let row = sqlx::query_as!(
            UserRow,
            "SELECT id, identity_id, role, email, name FROM users WHERE id = $1",
            id.0
        )
        .fetch_optional(tx.conn())
        .await?;
        PgUserRepository::decode_user(row)
    }

    async fn find_by_identity(&self, tx: &mut Tx, identity_id: IdentityId) -> Result<Option<User>, DbError> {
        let row = sqlx::query_as!(
            UserRow,
            "SELECT id, identity_id, role, email, name FROM users WHERE identity_id = $1",
            identity_id.0,
        )
        .fetch_optional(tx.conn())
        .await?;
        PgUserRepository::decode_user(row)
    }

    async fn insert_or_get_for_update(&self, tx: &mut Tx, user: User) -> Result<User, DbError> {
        let inserted = sqlx::query_as!(
            UserRow,
            "INSERT INTO users (id, identity_id, role, email, name) VALUES ($1, $2, $3, $4, $5)
             ON CONFLICT (identity_id) DO NOTHING
             RETURNING id, identity_id, role, email, name",
            user.id.0,
            user.identity_id.0,
            user.role.as_str(),
            user.profile.email,
            user.profile.name,
        )
        .fetch_optional(tx.conn())
        .await?;
        if let Some(row) = inserted {
            return Ok(row.try_into()?);
        }
        let existing = sqlx::query_as!(
            UserRow,
            "SELECT id, identity_id, role, email, name FROM users WHERE identity_id = $1 FOR UPDATE",
            user.identity_id.0,
        )
        .fetch_one(tx.conn())
        .await?;
        Ok(existing.try_into()?)
    }

    async fn save_profile(&self, tx: &mut Tx, user: &User) -> Result<(), DbError> {
        sqlx::query!(
            "UPDATE users SET email = $2, name = $3 WHERE id = $1",
            user.id.0,
            user.profile.email,
            user.profile.name,
        )
        .execute(tx.conn())
        .await?;
        Ok(())
    }
}

impl PgUserRepository {
    fn decode_user(row: Option<UserRow>) -> Result<Option<User>, DbError> {
        Ok(row.map(User::try_from).transpose()?)
    }
}
