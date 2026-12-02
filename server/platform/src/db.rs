//! Transaction handles. Handlers and job handlers open a transaction, build
//! repositories on it, call the use case and finish with `tx.commit(value)`.
//! `Committed<T>` can only be constructed by a commit, so a handler cannot
//! return success while its writes are still uncommitted. Dropping a
//! transaction without committing rolls it back.

use axum::response::{IntoResponse, Response};
use shared::Actor;
use sqlx::migrate::{MigrateError, Migrator};
use sqlx::postgres::PgPoolOptions;
use sqlx::{PgConnection, PgPool, Postgres, Transaction};

#[derive(Clone)]
pub struct Db {
    pool: PgPool,
}

impl Db {
    pub async fn connect(url: &str, max_connections: u32) -> Result<Self, sqlx::Error> {
        let pool = PgPoolOptions::new()
            .max_connections(max_connections)
            .connect(url)
            .await?;
        Ok(Self { pool })
    }

    /// Wraps an existing pool, e.g. the one `#[sqlx::test]` provides.
    pub fn from_pool(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Opens a `READ ONLY` transaction; Postgres rejects any write made through it.
    pub async fn read(&self, actor: Actor) -> Result<Tx, sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("SET TRANSACTION READ ONLY").execute(&mut *tx).await?;
        Ok(Tx { actor, tx })
    }

    pub async fn write(&self, actor: Actor) -> Result<Tx, sqlx::Error> {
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

    pub async fn commit<T>(self, value: T) -> Result<Committed<T>, sqlx::Error> {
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
}

impl<T: IntoResponse> IntoResponse for Committed<T> {
    fn into_response(self) -> Response {
        self.0.into_response()
    }
}
