//! Transaction handles. Handlers and job handlers open a transaction, build
//! repositories on it, call the use case and finish with `tx.commit(value)`.
//! `Committed<T>` can only be constructed by a commit, so a handler cannot
//! return success while its writes are still uncommitted. Dropping a
//! transaction without committing rolls it back.

use axum::response::{IntoResponse, Response};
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
    pub async fn read(&self) -> Result<ReadTx, sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("SET TRANSACTION READ ONLY").execute(&mut *tx).await?;
        Ok(ReadTx(tx))
    }

    pub async fn write(&self) -> Result<WriteTx, sqlx::Error> {
        Ok(WriteTx(self.pool.begin().await?))
    }

    pub async fn migrate(&self, migrator: &Migrator) -> Result<(), MigrateError> {
        migrator.run(&self.pool).await
    }
}

/// Connection access for queries that only read. Implemented by both transaction kinds.
pub trait ReadAccess: Send {
    fn conn(&mut self) -> &mut PgConnection;
}

/// Marker for transactions that may write and enqueue jobs. Only `WriteTx` implements it.
pub trait WriteAccess: ReadAccess {}

pub struct ReadTx(Transaction<'static, Postgres>);

pub struct WriteTx(Transaction<'static, Postgres>);

impl ReadAccess for ReadTx {
    fn conn(&mut self) -> &mut PgConnection {
        &mut self.0
    }
}

impl ReadAccess for WriteTx {
    fn conn(&mut self) -> &mut PgConnection {
        &mut self.0
    }
}

impl WriteAccess for WriteTx {}

impl ReadTx {
    pub async fn commit<T>(self, value: T) -> Result<Committed<T>, sqlx::Error> {
        self.0.commit().await?;
        Ok(Committed(value))
    }
}

impl WriteTx {
    pub async fn commit<T>(self, value: T) -> Result<Committed<T>, sqlx::Error> {
        self.0.commit().await?;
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
