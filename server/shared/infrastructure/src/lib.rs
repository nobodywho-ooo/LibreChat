//! What every module's infrastructure needs: configuration, telemetry, the HTTP error
//! type and page query, the Kratos client and proxy, the `CurrentActor` extractor, the
//! job queue with the payloads of jobs one module enqueues for another, and the
//! container engine running project sandboxes.

pub mod auth;
pub mod config;
pub mod error;
pub mod jobs;
pub mod kratos;
pub mod pagination;
pub mod sandbox;
pub mod telemetry;

pub use auth::{Authenticator, CurrentActor};
pub use config::{
    Config, MicrosoftConfig, OAuthClientConfig, OAuthConfig, SandboxConfig, TemporalConfig, WebSearchConfig,
    WorkspacesConfig,
};
pub use error::ApiError;
pub use jobs::{
    AuditEventPayload, JobPayload, JobQueue, JobWorkers, ProjectChangePayload, ProjectConversationsAction,
    ProjectRolePayload, RecordAuditEntryJob, RemoveProjectConversationsJob,
};
pub use kratos::KratosClient;
pub use kratos::proxy::KratosProxy;
pub use pagination::{PageQuery, PageToken};
pub use sandbox::{ExecOutput, SandboxEngine, SandboxEngineError, SandboxWorkspaces};
pub use telemetry::Telemetry;
