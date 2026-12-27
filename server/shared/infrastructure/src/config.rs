use std::net::SocketAddr;
use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("missing environment variable {0}")]
    Missing(&'static str),
    #[error("invalid value for {name}: {reason}")]
    Invalid { name: &'static str, reason: String },
}

/// Process configuration, read once at startup from the environment (and `server/.env`).
#[derive(Debug, Clone)]
pub struct Config {
    pub database_url: String,
    pub bind_addr: SocketAddr,
    /// Kratos public API as this server reaches it (whoami, proxied flows).
    pub kratos_public_url: String,
    pub kratos_admin_url: String,
    pub db_max_connections: u32,
    pub vllm_base_url: String,
    pub vllm_api_key: Option<String>,
    pub vllm_model: String,
    pub web_search: Option<WebSearchConfig>,
    pub workspaces: WorkspacesConfig,
    pub sandbox: Option<SandboxConfig>,
    pub oauth: Option<OAuthConfig>,
    pub harnesses_dir: Option<PathBuf>,
    pub harness_api_url: Option<String>,
}

#[derive(Debug, Clone)]
pub struct OAuthConfig {
    pub token_key: String,
    pub microsoft: Option<MicrosoftConfig>,
}

#[derive(Debug, Clone)]
pub struct OAuthClientConfig {
    pub issuer_url: String,
    pub client_id: String,
    pub client_secret: String,
}

#[derive(Debug, Clone)]
pub struct MicrosoftConfig {
    pub client: OAuthClientConfig,
    pub graph_url: String,
}

#[derive(Debug, Clone)]
pub struct WorkspacesConfig {
    pub dir: PathBuf,
    pub max_upload_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct WebSearchConfig {
    pub serper_api_url: String,
    pub serper_api_key: String,
    pub firecrawl_api_url: Option<String>,
    pub firecrawl_api_key: Option<String>,
    pub jina_api_url: Option<String>,
    pub jina_api_key: Option<String>,
    pub max_content_length: usize,
    pub chunk_size: usize,
    pub chunk_overlap: usize,
}

#[derive(Debug, Clone)]
pub struct SandboxConfig {
    pub socket: String,
    pub image: String,
    pub network: String,
    pub memory_bytes: i64,
    pub nano_cpus: i64,
    pub pids_limit: i64,
    pub run_timeout_secs: u64,
    pub workspaces_host_dir: Option<PathBuf>,
    pub skills_host_dir: Option<PathBuf>,
}

impl SandboxConfig {
    const DEFAULT_IMAGE: &str = "librechat-sandbox";
    const DEFAULT_NETWORK: &str = "librechat-sandbox";

    fn from_env() -> Result<Option<Self>, ConfigError> {
        let Some(socket) = Config::read_nonempty("SANDBOX_SOCKET") else {
            return Ok(None);
        };
        let memory_mib: i64 = Config::read_parsed("SANDBOX_MEMORY_MIB", "4096")?;
        let cpus: f64 = Config::read_parsed("SANDBOX_CPUS", "2")?;
        let pids_limit: i64 = Config::read_parsed("SANDBOX_PIDS_LIMIT", "1024")?;
        let run_timeout_secs: u64 = Config::read_parsed("SANDBOX_RUN_TIMEOUT_SECS", "60")?;
        if memory_mib <= 0 || cpus <= 0.0 || pids_limit <= 0 {
            return Err(ConfigError::Invalid {
                name: "SANDBOX_MEMORY_MIB",
                reason: "SANDBOX_MEMORY_MIB, SANDBOX_CPUS and SANDBOX_PIDS_LIMIT must be positive".into(),
            });
        }
        Ok(Some(Self {
            socket,
            image: Config::read_optional("SANDBOX_IMAGE", Self::DEFAULT_IMAGE),
            network: Config::read_optional("SANDBOX_NETWORK", Self::DEFAULT_NETWORK),
            memory_bytes: memory_mib * 1024 * 1024,
            nano_cpus: (cpus * 1e9) as i64,
            pids_limit,
            run_timeout_secs,
            workspaces_host_dir: Config::read_nonempty("SANDBOX_WORKSPACES_HOST_DIR").map(PathBuf::from),
            skills_host_dir: Self::locate_skills_host_dir()?,
        }))
    }

    // Containers mount the harness skills from the host; the engine needs an absolute path.
    fn locate_skills_host_dir() -> Result<Option<PathBuf>, ConfigError> {
        let Some(dir) = Config::read_nonempty("SANDBOX_SKILLS_HOST_DIR")
            .or_else(|| Config::read_nonempty("HARNESSES_DIR"))
        else {
            return Ok(None);
        };
        std::path::absolute(&dir)
            .map(Some)
            .map_err(|err| ConfigError::Invalid {
                name: "HARNESSES_DIR",
                reason: err.to_string(),
            })
    }
}

impl OAuthConfig {
    const MIN_TOKEN_KEY_LEN: usize = 32;

    fn from_env() -> Result<Option<Self>, ConfigError> {
        let Some(microsoft) = MicrosoftConfig::from_env()? else {
            return Ok(None);
        };
        let token_key = Config::read_required("OAUTH_TOKEN_KEY")?;
        if token_key.len() < Self::MIN_TOKEN_KEY_LEN {
            return Err(ConfigError::Invalid {
                name: "OAUTH_TOKEN_KEY",
                reason: format!("must be at least {} characters", Self::MIN_TOKEN_KEY_LEN),
            });
        }
        Ok(Some(Self {
            token_key,
            microsoft: Some(microsoft),
        }))
    }
}

impl MicrosoftConfig {
    fn from_env() -> Result<Option<Self>, ConfigError> {
        if Config::read_optional("MICROSOFT_SSO_ENABLED", "false") != "true" {
            return Ok(None);
        }
        let login_url = Config::read_optional("MICROSOFT_LOGIN_URL", "https://login.microsoftonline.com");
        let tenant_id = Config::read_required("MICROSOFT_TENANT_ID")?;
        Ok(Some(Self {
            client: OAuthClientConfig {
                issuer_url: format!("{}/{tenant_id}/v2.0", login_url.trim_end_matches('/')),
                client_id: Config::read_required("MICROSOFT_CLIENT_ID")?,
                client_secret: Config::read_required("MICROSOFT_CLIENT_SECRET")?,
            },
            graph_url: Config::read_optional("MICROSOFT_GRAPH_URL", "https://graph.microsoft.com/v1.0"),
        }))
    }
}

impl WorkspacesConfig {
    fn from_env() -> Result<Self, ConfigError> {
        let max_upload_mib: u64 = Config::read_parsed("FILES_MAX_UPLOAD_MIB", "100")?;
        if max_upload_mib == 0 {
            return Err(ConfigError::Invalid {
                name: "FILES_MAX_UPLOAD_MIB",
                reason: "must be positive".into(),
            });
        }
        Ok(Self {
            dir: PathBuf::from(Config::read_optional("WORKSPACES_DIR", "./data/workspaces")),
            max_upload_bytes: max_upload_mib * 1024 * 1024,
        })
    }
}

impl WebSearchConfig {
    fn from_env() -> Result<Option<Self>, ConfigError> {
        let Some(serper_api_key) = Config::read_nonempty("SERPER_API_KEY") else {
            return Ok(None);
        };
        let chunk_size: usize = Config::read_parsed("SEARCH_CHUNK_SIZE", "1500")?;
        let chunk_overlap: usize = Config::read_parsed("SEARCH_CHUNK_OVERLAP", "100")?;
        if chunk_size == 0 || chunk_overlap * 2 >= chunk_size {
            return Err(ConfigError::Invalid {
                name: "SEARCH_CHUNK_OVERLAP",
                reason: "must be less than half of a non-zero SEARCH_CHUNK_SIZE".into(),
            });
        }
        Ok(Some(Self {
            serper_api_url: Config::read_optional("SERPER_API_URL", "https://google.serper.dev"),
            serper_api_key,
            firecrawl_api_url: Config::read_nonempty("FIRECRAWL_API_URL"),
            firecrawl_api_key: Config::read_nonempty("FIRECRAWL_API_KEY"),
            jina_api_url: Config::read_nonempty("JINA_API_URL"),
            jina_api_key: Config::read_nonempty("JINA_API_KEY"),
            max_content_length: Config::read_parsed("SEARCH_MAX_CONTENT_LENGTH", "400000")?,
            chunk_size,
            chunk_overlap,
        }))
    }
}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        // A missing .env is normal outside local development.
        let _ = dotenvy::dotenv();

        Ok(Self {
            database_url: Self::read_required("DATABASE_URL")?,
            bind_addr: Self::read_parsed("BIND_ADDR", "127.0.0.1:3180")?,
            kratos_public_url: Self::read_optional("KRATOS_PUBLIC_URL", "http://localhost:4433"),
            kratos_admin_url: Self::read_optional("KRATOS_ADMIN_URL", "http://localhost:4434"),
            db_max_connections: Self::read_parsed("DB_MAX_CONNECTIONS", "10")?,
            vllm_base_url: Self::read_optional("VLLM_BASE_URL", "http://localhost:8000"),
            vllm_api_key: Self::read_nonempty("VLLM_API_KEY"),
            vllm_model: Self::read_optional("VLLM_MODEL", "default"),
            web_search: WebSearchConfig::from_env()?,
            workspaces: WorkspacesConfig::from_env()?,
            sandbox: SandboxConfig::from_env()?,
            oauth: OAuthConfig::from_env()?,
            harnesses_dir: Self::read_nonempty("HARNESSES_DIR").map(PathBuf::from),
            harness_api_url: Self::read_nonempty("HARNESS_API_URL"),
        })
    }

    fn read_nonempty(name: &'static str) -> Option<String> {
        std::env::var(name).ok().filter(|value| !value.is_empty())
    }

    fn read_required(name: &'static str) -> Result<String, ConfigError> {
        std::env::var(name).map_err(|_| ConfigError::Missing(name))
    }

    fn read_optional(name: &'static str, default: &str) -> String {
        std::env::var(name).unwrap_or_else(|_| default.to_owned())
    }

    fn read_parsed<T>(name: &'static str, default: &str) -> Result<T, ConfigError>
    where
        T: std::str::FromStr,
        T::Err: std::fmt::Display,
    {
        Self::read_optional(name, default)
            .parse()
            .map_err(|err: T::Err| ConfigError::Invalid {
                name,
                reason: err.to_string(),
            })
    }
}
