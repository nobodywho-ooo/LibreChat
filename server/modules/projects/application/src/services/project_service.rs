use projects_domain::{
    Project, ProjectDescription, ProjectInstructions, ProjectName, ProjectPolicy, ProjectRole,
};
use shared_application::{DbError, Page, PageRequest, Tx};
use shared_domain::{ConversationsOnProjectDelete, ProjectId};

use crate::{
    InsertProjectOutcome, ProjectJobs, ProjectRepository, ProjectSummaryView, ProjectView,
    UpdateProjectOutcome,
};

#[derive(Clone, Default)]
pub struct ProjectService<P: ProjectRepository, J: ProjectJobs> {
    projects: P,
    jobs: J,
}

#[derive(Debug, Clone)]
pub struct CreateProject {
    pub name: ProjectName,
    pub description: ProjectDescription,
    pub instructions: ProjectInstructions,
}

#[derive(Debug, Clone)]
pub struct UpdateProject {
    pub version: i64,
    pub name: Option<ProjectName>,
    pub description: Option<ProjectDescription>,
    pub instructions: Option<ProjectInstructions>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectDetail {
    pub project: ProjectView,
    pub role: ProjectRole,
}

#[derive(Debug, thiserror::Error)]
pub enum CreateProjectError {
    #[error("forbidden")]
    Forbidden,
    #[error("project name is taken")]
    NameTaken,
    #[error(transparent)]
    Database(#[from] DbError),
}

#[derive(Debug, thiserror::Error)]
pub enum ListProjectsError {
    #[error("forbidden")]
    Forbidden,
    #[error(transparent)]
    Database(#[from] DbError),
}

#[derive(Debug, thiserror::Error)]
pub enum GetProjectError {
    #[error("not found")]
    NotFound,
    #[error(transparent)]
    Database(#[from] DbError),
}

#[derive(Debug, thiserror::Error)]
pub enum UpdateProjectError {
    #[error("not found")]
    NotFound,
    #[error("forbidden")]
    Forbidden,
    #[error("project was changed since it was loaded")]
    Stale,
    #[error("project name is taken")]
    NameTaken,
    #[error(transparent)]
    Database(#[from] DbError),
}

#[derive(Debug, thiserror::Error)]
pub enum DeleteProjectError {
    #[error("not found")]
    NotFound,
    #[error("forbidden")]
    Forbidden,
    #[error(transparent)]
    Database(#[from] DbError),
}

impl<P: ProjectRepository, J: ProjectJobs> ProjectService<P, J> {
    pub fn new(projects: P, jobs: J) -> Self {
        Self { projects, jobs }
    }

    pub async fn create(&self, tx: &mut Tx, input: CreateProject) -> Result<ProjectId, CreateProjectError> {
        if !ProjectPolicy::can_create(tx.actor()) {
            return Err(CreateProjectError::Forbidden);
        }
        let Some(user) = tx.actor().user_id() else {
            return Err(CreateProjectError::Forbidden);
        };
        let project = Project::create(user, input.name, input.description, input.instructions);
        match self.projects.insert(tx, &project).await? {
            InsertProjectOutcome::Inserted => {
                self.jobs.enqueue_sandbox_sync(tx, project.id()).await?;
                Ok(project.id())
            }
            InsertProjectOutcome::NameTaken => Err(CreateProjectError::NameTaken),
        }
    }

    pub async fn list(
        &self,
        tx: &mut Tx,
        page: PageRequest,
    ) -> Result<Page<ProjectSummaryView>, ListProjectsError> {
        let Some(user) = tx.actor().user_id() else {
            return Err(ListProjectsError::Forbidden);
        };
        let rows = self
            .projects
            .list_by_member(tx, user, page.after, page.count_rows_to_fetch())
            .await?;
        Ok(Page::from_rows(rows, page, ProjectSummaryView::to_cursor))
    }

    pub async fn get_detail(&self, tx: &mut Tx, id: ProjectId) -> Result<ProjectDetail, GetProjectError> {
        let project = self
            .projects
            .find(tx, id)
            .await?
            .ok_or(GetProjectError::NotFound)?;
        if !ProjectPolicy::can_read(tx.actor(), &project) {
            return Err(GetProjectError::NotFound);
        }
        let Some(role) = tx.actor().user_id().and_then(|user| project.find_role(user)) else {
            return Err(GetProjectError::NotFound);
        };
        let view = self
            .projects
            .find_view(tx, id)
            .await?
            .ok_or(GetProjectError::NotFound)?;
        Ok(ProjectDetail { project: view, role })
    }

    pub async fn update(
        &self,
        tx: &mut Tx,
        id: ProjectId,
        input: UpdateProject,
    ) -> Result<(), UpdateProjectError> {
        let mut project = self
            .projects
            .find_for_update(tx, id)
            .await?
            .ok_or(UpdateProjectError::NotFound)?;
        if !ProjectPolicy::can_read(tx.actor(), &project) {
            return Err(UpdateProjectError::NotFound);
        }
        if !ProjectPolicy::can_edit(tx.actor(), &project) {
            return Err(UpdateProjectError::Forbidden);
        }
        let name = input.name.unwrap_or_else(|| project.name().clone());
        let description = input.description.unwrap_or_else(|| project.description().clone());
        let instructions = input
            .instructions
            .unwrap_or_else(|| project.instructions().clone());
        project
            .update_details(input.version, name, description, instructions)
            .map_err(|_| UpdateProjectError::Stale)?;
        match self.projects.update_details(tx, &project).await? {
            UpdateProjectOutcome::Updated { .. } => Ok(()),
            UpdateProjectOutcome::Stale => Err(UpdateProjectError::Stale),
            UpdateProjectOutcome::NameTaken => Err(UpdateProjectError::NameTaken),
        }
    }

    pub async fn delete(
        &self,
        tx: &mut Tx,
        id: ProjectId,
        conversations: ConversationsOnProjectDelete,
    ) -> Result<(), DeleteProjectError> {
        let project = self
            .projects
            .find_for_update(tx, id)
            .await?
            .ok_or(DeleteProjectError::NotFound)?;
        if !ProjectPolicy::can_read(tx.actor(), &project) {
            return Err(DeleteProjectError::NotFound);
        }
        if !ProjectPolicy::can_delete(tx.actor(), &project) {
            return Err(DeleteProjectError::Forbidden);
        }
        self.projects.delete(tx, id).await?;
        self.jobs
            .enqueue_conversation_removal(tx, id, conversations)
            .await?;
        self.jobs.enqueue_sandbox_sync(tx, id).await?;
        Ok(())
    }
}
