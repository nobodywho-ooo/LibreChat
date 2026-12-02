//! Background jobs and cron. No jobs exist yet; underway is wired in with the
//! first job so its queue migrations land together with a real consumer.

use anyhow::Context;
use server::shutdown_signal;
use shared_application::Db;
use shared_infrastructure::{Config, telemetry};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    telemetry::init();
    let config = Config::from_env()?;
    let _db = Db::connect(&config.database_url, config.db_max_connections)
        .await
        .context("connecting to Postgres")?;

    tracing::info!("worker started (no jobs registered)");
    shutdown_signal().await;
    Ok(())
}
