mod endpoints;
mod external;
mod file_delivery;
mod file_json;
mod jobs;
mod repositories;

use files_application::{FilePorts, FileService};

pub use endpoints::FileEndpoints;
pub use external::{HostProjectWorkspace, WorkspaceDownload};
pub use jobs::PgFileJobs;
pub use repositories::{PgProjectMemberRepository, PgUserNameRepository};

#[derive(Clone)]
pub struct HostFilePorts;

impl FilePorts for HostFilePorts {
    type Members = PgProjectMemberRepository;
    type Names = PgUserNameRepository;
    type Workspace = HostProjectWorkspace;
    type Jobs = PgFileJobs;
}

pub type Files = FileService<HostFilePorts>;
