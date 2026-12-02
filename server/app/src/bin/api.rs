use anyhow::Context;
use app::{AppState, router, shutdown_signal};
use platform::{Config, Db, KratosClient, telemetry};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    telemetry::init();
    let config = Config::from_env()?;
    let db = Db::connect(&config.database_url, config.db_max_connections)
        .await
        .context("connecting to Postgres")?;

    let kratos = KratosClient::new(&config.kratos_public_url)?;

    let listener = tokio::net::TcpListener::bind(config.bind_addr)
        .await
        .with_context(|| format!("binding {}", config.bind_addr))?;
    tracing::info!(addr = %config.bind_addr, "api listening");

    axum::serve(listener, router(AppState { db, kratos }))
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    Ok(())
}
