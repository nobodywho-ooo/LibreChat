use axum::extract::{FromRef, Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use projects_application::{
    AddMemberError, ChangeMemberRoleError, CreateProject, CreateProjectError, DeleteProjectError,
    GetProjectError, ListMemberCandidatesError, ListProjectsError, ProjectDetail, RemoveMemberError,
    UpdateProject, UpdateProjectError,
};
use projects_domain::{ProjectDescription, ProjectDetailsError, ProjectInstructions, ProjectName};
use serde::Deserialize;
use shared_application::{Committed, Db, Tx};
use shared_domain::{ConversationsOnProjectDelete, ProjectId, UserId};
use shared_infrastructure::{ApiError, Authenticator, CurrentActor, PageQuery};
use uuid::Uuid;

use crate::Projects;
use crate::project_json::{MemberCandidateJson, ProjectDetailJson, ProjectPageJson, RoleJson};

pub struct ProjectEndpoints;

#[derive(Deserialize)]
struct CreateBody {
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    instructions: String,
}

#[derive(Deserialize)]
struct UpdateBody {
    version: i64,
    name: Option<String>,
    description: Option<String>,
    instructions: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AddMemberBody {
    user_id: Uuid,
    role: RoleJson,
}

#[derive(Deserialize)]
struct ChangeMemberRoleBody {
    role: RoleJson,
}

#[derive(Deserialize)]
struct DeleteQuery {
    conversations: Option<String>,
}

impl ProjectEndpoints {
    pub fn build_router<S>() -> Router<S>
    where
        S: Authenticator,
        Db: FromRef<S>,
        Projects: FromRef<S>,
    {
        Router::new()
            .route("/projects", get(Self::list_projects).post(Self::create_project))
            .route(
                "/projects/{id}",
                get(Self::show_project)
                    .patch(Self::update_project)
                    .delete(Self::delete_project),
            )
            .route("/projects/{id}/members", post(Self::add_member))
            .route(
                "/projects/{id}/member-candidates",
                get(Self::list_member_candidates),
            )
            .route(
                "/projects/{id}/members/{user_id}",
                patch(Self::change_member_role).delete(Self::remove_member),
            )
    }

    async fn list_projects(
        State(db): State<Db>,
        State(projects): State<Projects>,
        CurrentActor { actor, .. }: CurrentActor,
        PageQuery(page): PageQuery,
    ) -> Result<Committed<Json<ProjectPageJson>>, ApiError> {
        let mut tx = db.read(actor).await?;
        let page = projects.list(&mut tx, page).await.map_err(|err| match err {
            ListProjectsError::Forbidden => ApiError::Forbidden,
            ListProjectsError::Database(err) => err.into(),
        })?;
        Ok(tx.commit(Json(ProjectPageJson::new(page))).await?)
    }

    async fn create_project(
        State(db): State<Db>,
        State(projects): State<Projects>,
        CurrentActor { actor, .. }: CurrentActor,
        Json(body): Json<CreateBody>,
    ) -> Result<Committed<(StatusCode, Json<ProjectDetailJson>)>, ApiError> {
        let input = CreateProject {
            name: ProjectName::parse(&body.name).map_err(Self::reject_invalid_details)?,
            description: ProjectDescription::parse(&body.description)
                .map_err(Self::reject_invalid_details)?,
            instructions: ProjectInstructions::parse(&body.instructions)
                .map_err(Self::reject_invalid_details)?,
        };
        let mut tx = db.write(actor).await?;
        let id = projects.create(&mut tx, input).await.map_err(|err| match err {
            CreateProjectError::Forbidden => ApiError::Forbidden,
            CreateProjectError::NameTaken => ApiError::Conflict {
                code: "project_name_taken",
            },
            CreateProjectError::Database(err) => err.into(),
        })?;
        let detail = Self::load_detail(&projects, &mut tx, id).await?;
        Ok(tx
            .commit((StatusCode::CREATED, Json(ProjectDetailJson::from(detail))))
            .await?)
    }

    async fn show_project(
        State(db): State<Db>,
        State(projects): State<Projects>,
        CurrentActor { actor, .. }: CurrentActor,
        Path(id): Path<Uuid>,
    ) -> Result<Committed<Json<ProjectDetailJson>>, ApiError> {
        let mut tx = db.read(actor).await?;
        let detail = Self::load_detail(&projects, &mut tx, ProjectId(id)).await?;
        Ok(tx.commit(Json(ProjectDetailJson::from(detail))).await?)
    }

    async fn update_project(
        State(db): State<Db>,
        State(projects): State<Projects>,
        CurrentActor { actor, .. }: CurrentActor,
        Path(id): Path<Uuid>,
        Json(body): Json<UpdateBody>,
    ) -> Result<Committed<Json<ProjectDetailJson>>, ApiError> {
        let input = UpdateProject {
            version: body.version,
            name: body
                .name
                .as_deref()
                .map(ProjectName::parse)
                .transpose()
                .map_err(Self::reject_invalid_details)?,
            description: body
                .description
                .as_deref()
                .map(ProjectDescription::parse)
                .transpose()
                .map_err(Self::reject_invalid_details)?,
            instructions: body
                .instructions
                .as_deref()
                .map(ProjectInstructions::parse)
                .transpose()
                .map_err(Self::reject_invalid_details)?,
        };
        let id = ProjectId(id);
        let mut tx = db.write(actor).await?;
        projects
            .update(&mut tx, id, input)
            .await
            .map_err(|err| match err {
                UpdateProjectError::NotFound => ApiError::NotFound,
                UpdateProjectError::Forbidden => ApiError::Forbidden,
                UpdateProjectError::Stale => ApiError::Conflict { code: "conflict" },
                UpdateProjectError::NameTaken => ApiError::Conflict {
                    code: "project_name_taken",
                },
                UpdateProjectError::Database(err) => err.into(),
            })?;
        let detail = Self::load_detail(&projects, &mut tx, id).await?;
        Ok(tx.commit(Json(ProjectDetailJson::from(detail))).await?)
    }

    async fn delete_project(
        State(db): State<Db>,
        State(projects): State<Projects>,
        CurrentActor { actor, .. }: CurrentActor,
        Path(id): Path<Uuid>,
        Query(query): Query<DeleteQuery>,
    ) -> Result<Committed<StatusCode>, ApiError> {
        let conversations = match query.conversations.as_deref() {
            Some("delete") => ConversationsOnProjectDelete::Delete,
            Some("archive") => ConversationsOnProjectDelete::Archive,
            _ => {
                return Err(ApiError::BadRequest {
                    code: "invalid_delete_mode",
                });
            }
        };
        let mut tx = db.write(actor).await?;
        projects
            .delete(&mut tx, ProjectId(id), conversations)
            .await
            .map_err(|err| match err {
                DeleteProjectError::NotFound => ApiError::NotFound,
                DeleteProjectError::Forbidden => ApiError::Forbidden,
                DeleteProjectError::Database(err) => err.into(),
            })?;
        Ok(tx.commit(StatusCode::NO_CONTENT).await?)
    }

    async fn list_member_candidates(
        State(db): State<Db>,
        State(projects): State<Projects>,
        CurrentActor { actor, .. }: CurrentActor,
        Path(id): Path<Uuid>,
    ) -> Result<Committed<Json<Vec<MemberCandidateJson>>>, ApiError> {
        let mut tx = db.read(actor).await?;
        let candidates = projects
            .list_member_candidates(&mut tx, ProjectId(id))
            .await
            .map_err(|err| match err {
                ListMemberCandidatesError::NotFound => ApiError::NotFound,
                ListMemberCandidatesError::Forbidden => ApiError::Forbidden,
                ListMemberCandidatesError::Database(err) => err.into(),
            })?;
        let candidates = candidates.into_iter().map(MemberCandidateJson::from).collect();
        Ok(tx.commit(Json(candidates)).await?)
    }

    async fn add_member(
        State(db): State<Db>,
        State(projects): State<Projects>,
        CurrentActor { actor, .. }: CurrentActor,
        Path(id): Path<Uuid>,
        Json(body): Json<AddMemberBody>,
    ) -> Result<Committed<Json<ProjectDetailJson>>, ApiError> {
        let id = ProjectId(id);
        let mut tx = db.write(actor).await?;
        projects
            .add_member(&mut tx, id, UserId(body.user_id), body.role.into())
            .await
            .map_err(|err| match err {
                AddMemberError::NotFound => ApiError::NotFound,
                AddMemberError::Forbidden => ApiError::Forbidden,
                AddMemberError::UserNotFound => ApiError::BadRequest { code: "unknown_user" },
                AddMemberError::AlreadyMember => ApiError::Conflict {
                    code: "already_member",
                },
                AddMemberError::Database(err) => err.into(),
            })?;
        let detail = Self::load_detail(&projects, &mut tx, id).await?;
        Ok(tx.commit(Json(ProjectDetailJson::from(detail))).await?)
    }

    async fn change_member_role(
        State(db): State<Db>,
        State(projects): State<Projects>,
        CurrentActor { actor, .. }: CurrentActor,
        Path((id, user_id)): Path<(Uuid, Uuid)>,
        Json(body): Json<ChangeMemberRoleBody>,
    ) -> Result<Committed<Json<ProjectDetailJson>>, ApiError> {
        let id = ProjectId(id);
        let mut tx = db.write(actor).await?;
        projects
            .change_member_role(&mut tx, id, UserId(user_id), body.role.into())
            .await
            .map_err(|err| match err {
                ChangeMemberRoleError::NotFound | ChangeMemberRoleError::NotMember => ApiError::NotFound,
                ChangeMemberRoleError::Forbidden => ApiError::Forbidden,
                ChangeMemberRoleError::LastAdmin => ApiError::Conflict { code: "last_admin" },
                ChangeMemberRoleError::Database(err) => err.into(),
            })?;
        let detail = Self::load_detail(&projects, &mut tx, id).await?;
        Ok(tx.commit(Json(ProjectDetailJson::from(detail))).await?)
    }

    async fn remove_member(
        State(db): State<Db>,
        State(projects): State<Projects>,
        CurrentActor { actor, .. }: CurrentActor,
        Path((id, user_id)): Path<(Uuid, Uuid)>,
    ) -> Result<Committed<StatusCode>, ApiError> {
        let mut tx = db.write(actor).await?;
        projects
            .remove_member(&mut tx, ProjectId(id), UserId(user_id))
            .await
            .map_err(|err| match err {
                RemoveMemberError::NotFound | RemoveMemberError::NotMember => ApiError::NotFound,
                RemoveMemberError::Forbidden => ApiError::Forbidden,
                RemoveMemberError::LastAdmin => ApiError::Conflict { code: "last_admin" },
                RemoveMemberError::Database(err) => err.into(),
            })?;
        Ok(tx.commit(StatusCode::NO_CONTENT).await?)
    }

    async fn load_detail(projects: &Projects, tx: &mut Tx, id: ProjectId) -> Result<ProjectDetail, ApiError> {
        projects.get_detail(tx, id).await.map_err(|err| match err {
            GetProjectError::NotFound => ApiError::NotFound,
            GetProjectError::Database(err) => err.into(),
        })
    }

    fn reject_invalid_details(err: ProjectDetailsError) -> ApiError {
        let code = match err {
            ProjectDetailsError::NameEmpty | ProjectDetailsError::NameTooLong => "invalid_project_name",
            ProjectDetailsError::DescriptionTooLong => "invalid_project_description",
            ProjectDetailsError::InstructionsTooLong => "invalid_project_instructions",
        };
        ApiError::BadRequest { code }
    }
}
