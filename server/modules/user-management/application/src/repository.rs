use platform::Tx;
use shared::{Role, UserId};
use user_management_domain::{IdentityId, User};
use uuid::Uuid;

pub(crate) struct Users<'t> {
    tx: &'t mut Tx,
}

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

fn to_user(row: Option<UserRow>) -> Result<Option<User>, sqlx::Error> {
    row.map(User::try_from).transpose()
}

impl<'t> Users<'t> {
    pub(crate) fn new(tx: &'t mut Tx) -> Self {
        Self { tx }
    }

    pub(crate) async fn find(&mut self, id: UserId) -> Result<Option<User>, sqlx::Error> {
        let row = sqlx::query_as!(
            UserRow,
            "SELECT id, identity_id, role FROM users WHERE id = $1",
            id.0
        )
        .fetch_optional(self.tx.conn())
        .await?;
        to_user(row)
    }

    pub(crate) async fn find_by_identity(
        &mut self,
        identity_id: IdentityId,
    ) -> Result<Option<User>, sqlx::Error> {
        let row = sqlx::query_as!(
            UserRow,
            "SELECT id, identity_id, role FROM users WHERE identity_id = $1",
            identity_id.0,
        )
        .fetch_optional(self.tx.conn())
        .await?;
        to_user(row)
    }

    pub(crate) async fn insert_or_get(&mut self, user: User) -> Result<User, sqlx::Error> {
        let inserted = sqlx::query_as!(
            UserRow,
            "INSERT INTO users (id, identity_id, role) VALUES ($1, $2, $3)
             ON CONFLICT (identity_id) DO NOTHING
             RETURNING id, identity_id, role",
            user.id.0,
            user.identity_id.0,
            user.role.as_str(),
        )
        .fetch_optional(self.tx.conn())
        .await?;
        if let Some(row) = inserted {
            return row.try_into();
        }
        self.find_by_identity(user.identity_id)
            .await?
            .ok_or(sqlx::Error::RowNotFound)
    }
}
