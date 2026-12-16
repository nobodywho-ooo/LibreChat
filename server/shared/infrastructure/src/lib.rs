//! What every module's infrastructure needs: configuration, telemetry, the
//! HTTP error type and page query, the Kratos client and proxy, the `CurrentActor` extractor, and
//! the job queue with the payloads of jobs one module enqueues for another.

pub mod auth;
pub mod config;
pub mod error;
pub mod jobs;
pub mod kratos;
pub mod pagination;
pub mod telemetry;

pub use auth::{Authenticator, CurrentActor};
pub use config::{Config, SandboxConfig, WebSearchConfig};
pub use error::ApiError;
pub use jobs::{JobPayload, JobQueue, JobWorkers, ProjectConversationsAction, RemoveProjectConversationsJob};
pub use kratos::KratosClient;
pub use kratos::proxy::KratosProxy;
pub use pagination::{PageQuery, PageToken};
pub use telemetry::Telemetry;
