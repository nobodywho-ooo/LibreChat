//! Applies `server/migrations`. Runs as its own deploy step, before api and worker.

use anyhow::Context;
use shared_application::Db;
use shared_infrastructure::{Config, telemetry};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    telemetry::init();
    let config = Config::from_env()?;
    let db = Db::connect(&config.database_url, 1)
        .await
        .context("connecting to Postgres")?;
    db.migrate(&server::MIGRATOR)
        .await
        .context("running migrations")?;
    tracing::info!("migrations applied");
    Ok(())
}
