use std::net::SocketAddr;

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
    pub db_max_connections: u32,
    pub vllm_base_url: String,
    pub vllm_api_key: Option<String>,
    pub vllm_model: String,
    pub web_search: Option<WebSearchConfig>,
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
            db_max_connections: Self::read_parsed("DB_MAX_CONNECTIONS", "10")?,
            vllm_base_url: Self::read_optional("VLLM_BASE_URL", "http://localhost:8000"),
            vllm_api_key: Self::read_nonempty("VLLM_API_KEY"),
            vllm_model: Self::read_optional("VLLM_MODEL", "default"),
            web_search: WebSearchConfig::from_env()?,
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
