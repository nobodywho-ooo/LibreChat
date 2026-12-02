//! Cross-cutting infrastructure shared by every module's infrastructure crate:
//! configuration, telemetry, database transactions and the HTTP error type.

pub mod auth;
pub mod config;
pub mod db;
pub mod error;
pub mod kratos;
pub mod telemetry;

pub use auth::{Authenticator, CurrentActor};
pub use config::Config;
pub use db::{Committed, Db, Tx};
pub use error::ApiError;
pub use kratos::KratosClient;
