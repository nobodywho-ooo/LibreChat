use anyhow::Context;
use chat_infrastructure::{Chat, EngineCodeSandbox, VllmClient, WebSearchClient};
use server::{AppState, Shutdown};
use shared_application::Db;
use shared_infrastructure::{Config, KratosClient, SandboxEngine, Telemetry};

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
    let web_search = config.web_search.as_ref().map(WebSearchClient::new).transpose()?;
    let sandbox = match config.sandbox.clone() {
        Some(sandbox) => Some(EngineCodeSandbox::new(
            SandboxEngine::connect(sandbox)
                .await
                .context("connecting to the container engine")?,
        )),
        None => None,
    };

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
            chat: Chat::new(db.clone(), model, web_search, sandbox),
            projects: projects_infrastructure::Projects::default(),
            audit: audit_infrastructure::Audit::default(),
        }
        .build_router(),
    )
    .with_graceful_shutdown(Shutdown::wait())
    .await?;
    Ok(())
}
