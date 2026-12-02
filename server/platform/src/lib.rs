//! Cross-cutting infrastructure shared by every module's infrastructure crate:
//! configuration, telemetry, database transactions and the HTTP error type.

pub mod config;
pub mod db;
pub mod error;
pub mod telemetry;

pub use config::Config;
pub use db::{Committed, Db, ReadAccess, ReadTx, WriteAccess, WriteTx};
pub use error::ApiError;
