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
            vllm_api_key: std::env::var("VLLM_API_KEY").ok().filter(|key| !key.is_empty()),
            vllm_model: Self::read_optional("VLLM_MODEL", "default"),
        })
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
