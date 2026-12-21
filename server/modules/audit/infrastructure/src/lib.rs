//! The Postgres repository, the job that records entries other modules publish, and
//! the endpoint listing a project's audit log with its JSON.

mod audit_json;
mod endpoints;
mod jobs;
mod repositories;

pub use endpoints::AuditEndpoints;
pub use jobs::RecordAuditEntryTask;
pub use repositories::PgAuditEntryRepository;

pub type Audit = audit_application::AuditService<PgAuditEntryRepository>;
