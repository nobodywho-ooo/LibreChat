use shared_application::{DbError, Tx};
use shared_domain::{Role, UserId};
use user_management_application::UserRepository;
use user_management_domain::{IdentityId, User};
use uuid::Uuid;

#[derive(Clone, Copy, Default)]
pub struct PgUserRepository;

struct UserRow {
    id: Uuid,
    identity_id: Uuid,
    role: String,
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
        })
    }
}

impl UserRepository for PgUserRepository {
    async fn find(&self, tx: &mut Tx, id: UserId) -> Result<Option<User>, DbError> {
        let row = sqlx::query_as!(
            UserRow,
            "SELECT id, identity_id, role FROM users WHERE id = $1",
            id.0
        )
        .fetch_optional(tx.conn())
        .await?;
        PgUserRepository::decode_user(row)
    }

    async fn find_by_identity(&self, tx: &mut Tx, identity_id: IdentityId) -> Result<Option<User>, DbError> {
        let row = sqlx::query_as!(
            UserRow,
            "SELECT id, identity_id, role FROM users WHERE identity_id = $1",
            identity_id.0,
        )
        .fetch_optional(tx.conn())
        .await?;
        PgUserRepository::decode_user(row)
    }

    async fn insert_or_get(&self, tx: &mut Tx, user: User) -> Result<User, DbError> {
        let inserted = sqlx::query_as!(
            UserRow,
            "INSERT INTO users (id, identity_id, role) VALUES ($1, $2, $3)
             ON CONFLICT (identity_id) DO NOTHING
             RETURNING id, identity_id, role",
            user.id.0,
            user.identity_id.0,
            user.role.as_str(),
        )
        .fetch_optional(tx.conn())
        .await?;
        if let Some(row) = inserted {
            return Ok(row.try_into()?);
        }
        self.find_by_identity(tx, user.identity_id)
            .await?
            .ok_or_else(|| sqlx::Error::RowNotFound.into())
    }
}

impl PgUserRepository {
    fn decode_user(row: Option<UserRow>) -> Result<Option<User>, DbError> {
        Ok(row.map(User::try_from).transpose()?)
    }
}
