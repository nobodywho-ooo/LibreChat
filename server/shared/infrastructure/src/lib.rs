//! What every module's infrastructure needs: configuration, telemetry, the
//! HTTP error type, the Kratos client and proxy, and the `CurrentActor` extractor.

pub mod auth;
pub mod config;
pub mod error;
pub mod kratos;
pub mod telemetry;

pub use auth::{Authenticator, CurrentActor};
pub use config::{Config, WebSearchConfig};
pub use error::ApiError;
pub use kratos::KratosClient;
pub use kratos::proxy::KratosProxy;
pub use telemetry::Telemetry;
