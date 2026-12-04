//! Background jobs and cron. No jobs exist yet; underway is wired in with the
//! first job so its queue migrations land together with a real consumer.

use anyhow::Context;
use server::Shutdown;
use shared_application::Db;
use shared_infrastructure::{Config, Telemetry};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    Telemetry::init();
    let config = Config::from_env()?;
    let _db = Db::connect(&config.database_url, config.db_max_connections)
        .await
        .context("connecting to Postgres")?;

    tracing::info!("worker started (no jobs registered)");
    Shutdown::wait().await;
    Ok(())
}
