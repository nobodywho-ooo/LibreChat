use anyhow::Context;
use server::{AppState, Shutdown};
use shared_application::Db;
use shared_infrastructure::{Config, KratosClient, Telemetry};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    Telemetry::init();
    let config = Config::from_env()?;
    let db = Db::connect(&config.database_url, config.db_max_connections)
        .await
        .context("connecting to Postgres")?;

    let kratos = KratosClient::new(&config.kratos_public_url)?;

    let listener = tokio::net::TcpListener::bind(config.bind_addr)
        .await
        .with_context(|| format!("binding {}", config.bind_addr))?;
    tracing::info!(addr = %config.bind_addr, "api listening");

    axum::serve(
        listener,
        AppState {
            db,
            kratos,
            user_management: user_management_infrastructure::Service::default(),
        }
        .build_router(),
    )
    .with_graceful_shutdown(Shutdown::wait())
    .await?;
    Ok(())
}
