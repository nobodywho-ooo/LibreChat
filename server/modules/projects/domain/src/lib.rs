//! Projects: named groups of people with shared instructions for the model, each
//! with its own sandbox container. Which conversations belong to a project is chat's
//! to know; a project keeps only their count and latest activity.

mod policy;
mod project;
mod project_details;
mod sandbox;

pub use policy::ProjectPolicy;
pub use project::{AlreadyMember, MemberChangeError, Project, StaleProjectVersion};
pub use project_details::{ProjectDescription, ProjectDetailsError, ProjectInstructions, ProjectName};
pub use sandbox::SandboxTarget;
pub use shared_domain::ProjectRole;
