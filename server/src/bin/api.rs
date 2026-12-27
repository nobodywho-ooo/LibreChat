use anyhow::Context;
use chat_infrastructure::{
    Chat, EngineCodeSandbox, GraphOneDrive, OAuthProvider, OAuthTokens, TemporalHarnessRuntime,
    TurnWorkflows, VllmClient, WebSearchClient,
};
use files_infrastructure::{
    Files, HostProjectWorkspace, PgFileJobs, PgProjectMemberRepository, PgUserNameRepository,
};
use server::{AppState, Shutdown};
use shared_application::Db;
use shared_infrastructure::{Config, KratosClient, OAuthConfig, SandboxEngine, SandboxWorkspaces, Telemetry};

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
    let workspaces = SandboxWorkspaces::open(&config.workspaces)
        .with_context(|| format!("opening {}", config.workspaces.dir.display()))?;
    let sandbox = match config.sandbox.clone() {
        Some(sandbox) => Some(EngineCodeSandbox::new(
            SandboxEngine::connect(sandbox, workspaces.clone())
                .await
                .context("connecting to the container engine")?,
        )),
        None => None,
    };
    let onedrive = match &config.oauth {
        Some(OAuthConfig {
            token_key,
            microsoft: Some(microsoft),
        }) => {
            let tokens = OAuthTokens::new(db.clone(), token_key, &config.kratos_admin_url)?.register(
                OAuthProvider::Microsoft,
                microsoft.client.clone(),
                Some(GraphOneDrive::REFRESH_SCOPE),
            );
            Some(GraphOneDrive::new(&microsoft.graph_url, tokens)?)
        }
        _ => None,
    };

    let temporal = match &config.temporal {
        Some(temporal) => Some(
            TurnWorkflows::connect_client(&temporal.address, &temporal.namespace)
                .await
                .with_context(|| format!("connecting to Temporal at {}", temporal.address))?,
        ),
        None => None,
    };
    let harness = match (
        &temporal,
        config.temporal.as_ref().and_then(|t| t.harnesses_file.as_ref()),
    ) {
        (Some(client), Some(path)) => {
            let harnesses = TemporalHarnessRuntime::read_harnesses(path)
                .with_context(|| format!("reading {}", path.display()))?;
            Some(TemporalHarnessRuntime::new(client.clone(), harnesses))
        }
        _ => None,
    };
    let mut chat = Chat::new(db.clone(), model, web_search, sandbox, onedrive, harness);
    if let Some(client) = temporal {
        chat = chat.attach_turn_workflows(TurnWorkflows::from_client(client));
    }
    let worker = chat.build_turn_worker().transpose()?;

    let listener = tokio::net::TcpListener::bind(config.bind_addr)
        .await
        .with_context(|| format!("binding {}", config.bind_addr))?;
    tracing::info!(addr = %config.bind_addr, "api listening");

    let serve = axum::serve(
        listener,
        AppState {
            db: db.clone(),
            kratos,
            user_management: user_management_infrastructure::Service::default(),
            chat,
            projects: projects_infrastructure::Projects::default(),
            files: Files::new(
                PgProjectMemberRepository,
                PgUserNameRepository,
                HostProjectWorkspace::new(workspaces, config.workspaces.max_upload_bytes),
                PgFileJobs,
            ),
            audit: audit_infrastructure::Audit::default(),
        }
        .build_router(),
    )
    .with_graceful_shutdown(Shutdown::wait());
    match worker {
        // The worker runs turns in this process, next to the generations clients stream from.
        Some(mut worker) => tokio::select! {
            served = serve => served?,
            ran = worker.run() => ran.context("running the Temporal worker")?,
        },
        None => serve.await?,
    }
    Ok(())
}
