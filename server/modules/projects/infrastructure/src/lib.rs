//! The Postgres repository, the HTTP endpoints and their JSON, the container engine
//! client, and the jobs projects enqueue and run.

mod endpoints;
mod external;
mod jobs;
mod project_json;
mod repositories;

pub use endpoints::ProjectEndpoints;
pub use external::PodmanSandboxRuntime;
pub use jobs::{PgProjectJobs, SyncProjectSandboxJob, SyncProjectSandboxTask};
pub use repositories::PgProjectRepository;

pub type Projects = projects_application::ProjectService<PgProjectRepository, PgProjectJobs>;
