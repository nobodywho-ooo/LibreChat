use anyhow::Context;
use chat_infrastructure::{Chat, VllmClient};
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
    let model = VllmClient::new(
        &config.vllm_base_url,
        config.vllm_api_key.as_deref(),
        &config.vllm_model,
    )?;

    let listener = tokio::net::TcpListener::bind(config.bind_addr)
        .await
        .with_context(|| format!("binding {}", config.bind_addr))?;
    tracing::info!(addr = %config.bind_addr, "api listening");

    axum::serve(
        listener,
        AppState {
            db: db.clone(),
            kratos,
            user_management: user_management_infrastructure::Service::default(),
            chat: Chat::new(db.clone(), model),
        }
        .build_router(),
    )
    .with_graceful_shutdown(Shutdown::wait())
    .await?;
    Ok(())
}
