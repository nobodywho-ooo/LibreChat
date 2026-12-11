use chat_domain::{
    ConversationId, ConversationsOnProjectDelete, Project, ProjectDescription, ProjectId,
    ProjectInstructions, ProjectName, ProjectPolicy, ProjectRole,
};
use shared_application::{DbError, Tx};

use crate::{
    ConversationRepository, InsertProjectOutcome, ProjectCursor, ProjectRepository, ProjectSummaryView,
    ProjectView, UpdateProjectOutcome,
};

#[derive(Clone)]
pub struct ProjectService<P: ProjectRepository, C: ConversationRepository> {
    projects: P,
    conversations: C,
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

impl<P: ProjectRepository, C: ConversationRepository> ProjectService<P, C> {
    pub fn new(projects: P, conversations: C) -> Self {
        Self {
            projects,
            conversations,
        }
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
            InsertProjectOutcome::Inserted => Ok(project.id()),
            InsertProjectOutcome::NameTaken => Err(CreateProjectError::NameTaken),
        }
    }

    pub async fn list(
        &self,
        tx: &mut Tx,
        after: Option<ProjectCursor>,
        limit: u32,
    ) -> Result<Vec<ProjectSummaryView>, ListProjectsError> {
        let Some(user) = tx.actor().user_id() else {
            return Err(ListProjectsError::Forbidden);
        };
        Ok(self.projects.list_by_member(tx, user, after, limit).await?)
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
    ) -> Result<Vec<ConversationId>, DeleteProjectError> {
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
        let deleted = match conversations {
            ConversationsOnProjectDelete::Delete => self.conversations.delete_by_project(tx, id).await?,
            ConversationsOnProjectDelete::Archive => {
                self.conversations.archive_by_project(tx, id).await?;
                Vec::new()
            }
        };
        self.projects.delete(tx, id).await?;
        Ok(deleted)
    }
}
