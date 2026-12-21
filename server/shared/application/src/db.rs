//! Transaction handles. Handlers and job handlers open a transaction, call the
//! use case with it and finish with `tx.commit(value)`. `Committed<T>` can only
//! be constructed by a commit, so a handler cannot return success while its
//! writes are still uncommitted. Dropping a transaction without committing
//! rolls it back.

use shared_domain::Actor;
use sqlx::migrate::{MigrateError, Migrator};
use sqlx::postgres::PgPoolOptions;
use sqlx::{PgConnection, PgPool, Postgres, Transaction};

/// A database failure. Opaque to use cases: they pass it on, infrastructure logs it.
#[derive(Debug, thiserror::Error)]
#[error(transparent)]
pub struct DbError(#[from] sqlx::Error);

#[derive(Clone)]
pub struct Db {
    pool: PgPool,
}

impl Db {
    pub async fn connect(url: &str, max_connections: u32) -> Result<Self, DbError> {
        let pool = PgPoolOptions::new()
            .max_connections(max_connections)
            .connect(url)
            .await?;
        Ok(Self { pool })
    }

    pub fn from_pool(pool: PgPool) -> Self {
        Self { pool }
    }

    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    pub async fn read(&self, actor: Actor) -> Result<Tx, DbError> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("SET TRANSACTION READ ONLY").execute(&mut *tx).await?;
        Ok(Tx { actor, tx })
    }

    pub async fn write(&self, actor: Actor) -> Result<Tx, DbError> {
        Ok(Tx {
            actor,
            tx: self.pool.begin().await?,
        })
    }

    pub async fn migrate(&self, migrator: &Migrator) -> Result<(), MigrateError> {
        migrator.run(&self.pool).await
    }
}

/// A unit of work: an open transaction and the actor it runs on behalf of.
pub struct Tx {
    actor: Actor,
    tx: Transaction<'static, Postgres>,
}

impl Tx {
    pub fn actor(&self) -> &Actor {
        &self.actor
    }

    pub fn conn(&mut self) -> &mut PgConnection {
        &mut self.tx
    }

    pub async fn commit<T>(self, value: T) -> Result<Committed<T>, DbError> {
        self.tx.commit().await?;
        Ok(Committed(value))
    }
}

/// A value whose transaction has committed. The only way to construct it is `commit`.
#[must_use]
pub struct Committed<T>(T);

impl<T> Committed<T> {
    pub fn into_inner(self) -> T {
        self.0
    }

    pub async fn try_map<U, E, F>(self, f: impl FnOnce(T) -> F) -> Result<Committed<U>, E>
    where
        F: Future<Output = Result<U, E>>,
    {
        Ok(Committed(f(self.0).await?))
    }
}

#[cfg(feature = "http")]
impl<T: axum::response::IntoResponse> axum::response::IntoResponse for Committed<T> {
    fn into_response(self) -> axum::response::Response {
        self.0.into_response()
    }
}
