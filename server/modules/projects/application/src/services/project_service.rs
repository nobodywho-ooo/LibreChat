use projects_domain::{
    MemberChangeError, Project, ProjectDescription, ProjectInstructions, ProjectName, ProjectPolicy,
    ProjectRole,
};
use shared_application::{DbError, Page, PageRequest, Tx};
use shared_domain::{AuditEvent, ConversationsOnProjectDelete, ProjectId, UserId};

use crate::{
    InsertMemberOutcome, InsertProjectOutcome, MemberCandidateView, ProjectJobs, ProjectRepository,
    ProjectSummaryView, ProjectView, UpdateProjectOutcome,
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

#[derive(Debug, thiserror::Error)]
pub enum AddMemberError {
    #[error("not found")]
    NotFound,
    #[error("forbidden")]
    Forbidden,
    #[error("user not found")]
    UserNotFound,
    #[error("user is already a member")]
    AlreadyMember,
    #[error(transparent)]
    Database(#[from] DbError),
}

#[derive(Debug, thiserror::Error)]
pub enum ListMemberCandidatesError {
    #[error("not found")]
    NotFound,
    #[error("forbidden")]
    Forbidden,
    #[error(transparent)]
    Database(#[from] DbError),
}

#[derive(Debug, thiserror::Error)]
pub enum ChangeMemberRoleError {
    #[error("not found")]
    NotFound,
    #[error("forbidden")]
    Forbidden,
    #[error("user is not a member")]
    NotMember,
    #[error("a project keeps at least one admin")]
    LastAdmin,
    #[error(transparent)]
    Database(#[from] DbError),
}

#[derive(Debug, thiserror::Error)]
pub enum RemoveMemberError {
    #[error("not found")]
    NotFound,
    #[error("forbidden")]
    Forbidden,
    #[error("user is not a member")]
    NotMember,
    #[error("a project keeps at least one admin")]
    LastAdmin,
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
                let event = AuditEvent::ProjectCreated {
                    project: project.id(),
                    name: project.name().as_str().to_owned(),
                };
                self.jobs.enqueue_audit_entry(tx, event).await?;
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
        let changes = project
            .update_details(input.version, name, description, instructions)
            .map_err(|_| UpdateProjectError::Stale)?;
        match self.projects.update_details(tx, &project).await? {
            UpdateProjectOutcome::Updated { .. } if changes.is_empty() => Ok(()),
            UpdateProjectOutcome::Updated { .. } => {
                let event = AuditEvent::ProjectUpdated { project: id, changes };
                self.jobs.enqueue_audit_entry(tx, event).await?;
                Ok(())
            }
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
        let event = AuditEvent::ProjectDeleted {
            project: id,
            name: project.name().as_str().to_owned(),
            conversations,
        };
        self.jobs.enqueue_audit_entry(tx, event).await?;
        Ok(())
    }

    pub async fn list_member_candidates(
        &self,
        tx: &mut Tx,
        id: ProjectId,
    ) -> Result<Vec<MemberCandidateView>, ListMemberCandidatesError> {
        let project = self
            .projects
            .find(tx, id)
            .await?
            .ok_or(ListMemberCandidatesError::NotFound)?;
        if !ProjectPolicy::can_read(tx.actor(), &project) {
            return Err(ListMemberCandidatesError::NotFound);
        }
        if !ProjectPolicy::can_manage_members(tx.actor(), &project) {
            return Err(ListMemberCandidatesError::Forbidden);
        }
        Ok(self.projects.list_member_candidates(tx, id).await?)
    }

    pub async fn add_member(
        &self,
        tx: &mut Tx,
        id: ProjectId,
        user: UserId,
        role: ProjectRole,
    ) -> Result<(), AddMemberError> {
        let project = self.find_for_member_change(tx, id).await?;
        self.insert_member(tx, project, user, role).await
    }

    async fn find_for_member_change(&self, tx: &mut Tx, id: ProjectId) -> Result<Project, AddMemberError> {
        let project = self
            .projects
            .find_for_update(tx, id)
            .await?
            .ok_or(AddMemberError::NotFound)?;
        if !ProjectPolicy::can_read(tx.actor(), &project) {
            return Err(AddMemberError::NotFound);
        }
        if !ProjectPolicy::can_manage_members(tx.actor(), &project) {
            return Err(AddMemberError::Forbidden);
        }
        Ok(project)
    }

    async fn insert_member(
        &self,
        tx: &mut Tx,
        mut project: Project,
        user: UserId,
        role: ProjectRole,
    ) -> Result<(), AddMemberError> {
        let id = project.id();
        project
            .add_member(user, role)
            .map_err(|_| AddMemberError::AlreadyMember)?;
        match self.projects.insert_member(tx, id, user, role).await? {
            InsertMemberOutcome::Inserted => {
                let event = AuditEvent::ProjectMemberAdded {
                    project: id,
                    member: user,
                    role,
                };
                self.jobs.enqueue_audit_entry(tx, event).await?;
                Ok(())
            }
            InsertMemberOutcome::UserNotFound => Err(AddMemberError::UserNotFound),
        }
    }

    pub async fn change_member_role(
        &self,
        tx: &mut Tx,
        id: ProjectId,
        user: UserId,
        role: ProjectRole,
    ) -> Result<(), ChangeMemberRoleError> {
        let mut project = self
            .projects
            .find_for_update(tx, id)
            .await?
            .ok_or(ChangeMemberRoleError::NotFound)?;
        if !ProjectPolicy::can_read(tx.actor(), &project) {
            return Err(ChangeMemberRoleError::NotFound);
        }
        if !ProjectPolicy::can_manage_members(tx.actor(), &project) {
            return Err(ChangeMemberRoleError::Forbidden);
        }
        let previous = project.change_member_role(user, role).map_err(|err| match err {
            MemberChangeError::NotMember => ChangeMemberRoleError::NotMember,
            MemberChangeError::LastAdmin => ChangeMemberRoleError::LastAdmin,
        })?;
        if previous == role {
            return Ok(());
        }
        self.projects.update_member_role(tx, id, user, role).await?;
        let event = AuditEvent::ProjectMemberRoleChanged {
            project: id,
            member: user,
            old_role: previous,
            new_role: role,
        };
        self.jobs.enqueue_audit_entry(tx, event).await?;
        Ok(())
    }

    pub async fn remove_member(
        &self,
        tx: &mut Tx,
        id: ProjectId,
        user: UserId,
    ) -> Result<(), RemoveMemberError> {
        let mut project = self
            .projects
            .find_for_update(tx, id)
            .await?
            .ok_or(RemoveMemberError::NotFound)?;
        if !ProjectPolicy::can_read(tx.actor(), &project) {
            return Err(RemoveMemberError::NotFound);
        }
        if !ProjectPolicy::can_manage_members(tx.actor(), &project) {
            return Err(RemoveMemberError::Forbidden);
        }
        let previous = project.remove_member(user).map_err(|err| match err {
            MemberChangeError::NotMember => RemoveMemberError::NotMember,
            MemberChangeError::LastAdmin => RemoveMemberError::LastAdmin,
        })?;
        self.projects.delete_member(tx, id, user).await?;
        let event = AuditEvent::ProjectMemberRemoved {
            project: id,
            member: user,
            role: previous,
        };
        self.jobs.enqueue_audit_entry(tx, event).await?;
        Ok(())
    }
}
