use tracing_subscriber::{EnvFilter, fmt, prelude::*};

pub struct Telemetry;

impl Telemetry {
    pub fn init() {
        let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
        let json = std::env::var("LOG_FORMAT").is_ok_and(|v| v == "json");

        let registry = tracing_subscriber::registry().with(filter);
        if json {
            registry.with(fmt::layer().json()).init();
        } else {
            registry.with(fmt::layer()).init();
        }
    }
}
