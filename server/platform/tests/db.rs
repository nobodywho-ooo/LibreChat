#![allow(clippy::unwrap_used)]

use platform::Db;
use shared::Actor;

/// Every table attaches `touch_row()` as a BEFORE UPDATE trigger; it must bump
/// `version` and `updated_at` without the application setting them.
#[sqlx::test(migrations = "../migrations")]
async fn touch_row_bumps_version_and_updated_at(pool: sqlx::PgPool) -> sqlx::Result<()> {
    let db = Db::from_pool(pool);
    let mut tx = db.write(Actor::System).await?;

    sqlx::query(
        "CREATE TABLE things (
            id         int PRIMARY KEY,
            name       text NOT NULL,
            created_at timestamptz NOT NULL DEFAULT now(),
            updated_at timestamptz NOT NULL DEFAULT now(),
            version    bigint NOT NULL DEFAULT 1
        )",
    )
    .execute(tx.conn())
    .await?;
    sqlx::query(
        "CREATE TRIGGER things_touch BEFORE UPDATE ON things FOR EACH ROW EXECUTE FUNCTION touch_row()",
    )
    .execute(tx.conn())
    .await?;
    sqlx::query("INSERT INTO things (id, name, updated_at) VALUES (1, 'a', now() - interval '1 day')")
        .execute(tx.conn())
        .await?;

    let (version, touched): (i64, bool) = sqlx::query_as(
        "UPDATE things SET name = 'b', version = 99 WHERE id = 1
         RETURNING version, updated_at > now() - interval '1 minute'",
    )
    .fetch_one(tx.conn())
    .await?;

    assert_eq!(version, 2, "trigger owns version; the app's value is ignored");
    assert!(touched);
    tx.commit(()).await?.into_inner();
    Ok(())
}

#[sqlx::test(migrations = "../migrations")]
async fn read_tx_rejects_writes(pool: sqlx::PgPool) -> sqlx::Result<()> {
    let db = Db::from_pool(pool);
    let mut tx = db.read(Actor::System).await?;
    let result = sqlx::query("CREATE TABLE nope (id int)").execute(tx.conn()).await;
    assert!(result.is_err());
    Ok(())
}
