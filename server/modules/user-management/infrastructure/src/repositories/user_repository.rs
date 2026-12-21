use chrono::{DateTime, Utc};
use shared_application::{DbError, Tx};
use shared_domain::{Role, UserId};
use user_management_application::{
    SortDirection, UserListItemView, UserListQuery, UserListView, UserRepository, UserSort,
};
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

struct UserListRow {
    id: Uuid,
    role: String,
    email: String,
    name: String,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    total: Option<i64>,
}

impl TryFrom<UserListRow> for UserListItemView {
    type Error = sqlx::Error;

    fn try_from(row: UserListRow) -> Result<Self, Self::Error> {
        Ok(UserListItemView {
            id: UserId(row.id),
            role: row
                .role
                .parse::<Role>()
                .map_err(|err| sqlx::Error::Decode(Box::new(err)))?,
            email: row.email,
            name: row.name,
            created_at: row.created_at,
            updated_at: row.updated_at,
        })
    }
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

    async fn list(&self, tx: &mut Tx, query: &UserListQuery) -> Result<UserListView, DbError> {
        let sort = match query.sort {
            UserSort::CreatedAt => "created_at",
            UserSort::Name => "name",
            UserSort::Email => "email",
        };
        let ascending = query.direction == SortDirection::Asc;
        let search = query
            .search
            .as_deref()
            .map(str::trim)
            .filter(|search| !search.is_empty())
            .map(|search| format!("%{}%", PgUserRepository::escape_like(search)));
        // Sort column and direction are bound values picked from enums, so the
        // statement stays static; each CASE is NULL unless it is the chosen order.
        let rows = sqlx::query_as!(
            UserListRow,
            r#"SELECT id, role, email, name, created_at, updated_at, COUNT(*) OVER () AS total
               FROM users
               WHERE ($1::text IS NULL OR name ILIKE $1 OR email ILIKE $1)
                 AND ($2::text IS NULL OR role = $2)
               ORDER BY
                 CASE WHEN $3 = 'name' AND $4 THEN lower(name) END ASC,
                 CASE WHEN $3 = 'name' AND NOT $4 THEN lower(name) END DESC,
                 CASE WHEN $3 = 'email' AND $4 THEN lower(email) END ASC,
                 CASE WHEN $3 = 'email' AND NOT $4 THEN lower(email) END DESC,
                 CASE WHEN $3 = 'created_at' AND $4 THEN created_at END ASC,
                 CASE WHEN $3 = 'created_at' AND NOT $4 THEN created_at END DESC,
                 id
               LIMIT $5 OFFSET $6"#,
            search,
            query.role.map(Role::as_str),
            sort,
            ascending,
            i64::from(query.limit),
            i64::from(query.offset),
        )
        .fetch_all(tx.conn())
        .await?;
        let total = match rows.first() {
            Some(row) => row.total.unwrap_or(0),
            None => self.count(tx, search.as_deref(), query.role).await?,
        };
        let users = rows
            .into_iter()
            .map(UserListItemView::try_from)
            .collect::<Result<_, _>>()?;
        Ok(UserListView { users, total })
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
    async fn count(&self, tx: &mut Tx, search: Option<&str>, role: Option<Role>) -> Result<i64, DbError> {
        let total = sqlx::query_scalar!(
            r#"SELECT COUNT(*) AS "total!" FROM users
               WHERE ($1::text IS NULL OR name ILIKE $1 OR email ILIKE $1)
                 AND ($2::text IS NULL OR role = $2)"#,
            search,
            role.map(Role::as_str),
        )
        .fetch_one(tx.conn())
        .await?;
        Ok(total)
    }

    fn escape_like(search: &str) -> String {
        search
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    }

    fn decode_user(row: Option<UserRow>) -> Result<Option<User>, DbError> {
        Ok(row.map(User::try_from).transpose()?)
    }
}
