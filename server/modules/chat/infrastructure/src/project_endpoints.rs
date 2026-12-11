use axum::extract::{FromRef, Path, Query, State};
use axum::http::StatusCode;
use axum::routing::get;
use axum::{Json, Router};
use chat_application::{
    CreateProject, CreateProjectError, DeleteProjectError, GetProjectError, ListProjectsError, ProjectCursor,
    ProjectDetail, UpdateProject, UpdateProjectError,
};
use chat_domain::{
    ConversationsOnProjectDelete, ProjectDescription, ProjectDetailsError, ProjectId, ProjectInstructions,
    ProjectName,
};
use chrono::DateTime;
use serde::Deserialize;
use shared_application::{Committed, Db, Tx};
use shared_infrastructure::{ApiError, Authenticator, CurrentActor};
use uuid::Uuid;

use crate::Chat;
use crate::project_json::{ProjectDetailJson, ProjectPageJson};

const DEFAULT_PAGE_SIZE: u32 = 25;
const MAX_PAGE_SIZE: u32 = 100;

pub(crate) struct ProjectEndpoints;

#[derive(Deserialize)]
struct ListQuery {
    cursor: Option<String>,
    limit: Option<u32>,
}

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
struct DeleteQuery {
    conversations: Option<String>,
}

impl ProjectEndpoints {
    pub(crate) fn build_router<S>() -> Router<S>
    where
        S: Authenticator,
        Db: FromRef<S>,
        Chat: FromRef<S>,
    {
        Router::new()
            .route("/projects", get(Self::list_projects).post(Self::create_project))
            .route(
                "/projects/{id}",
                get(Self::show_project)
                    .patch(Self::update_project)
                    .delete(Self::delete_project),
            )
    }

    async fn list_projects(
        State(db): State<Db>,
        State(chat): State<Chat>,
        CurrentActor { actor, .. }: CurrentActor,
        Query(query): Query<ListQuery>,
    ) -> Result<Committed<Json<ProjectPageJson>>, ApiError> {
        let after = query.cursor.as_deref().map(Self::parse_cursor).transpose()?;
        let limit = query.limit.unwrap_or(DEFAULT_PAGE_SIZE).clamp(1, MAX_PAGE_SIZE);
        let mut tx = db.read(actor).await?;
        let mut page = chat
            .projects
            .list(&mut tx, after, limit + 1)
            .await
            .map_err(|err| match err {
                ListProjectsError::Forbidden => ApiError::Forbidden,
                ListProjectsError::Database(err) => err.into(),
            })?;
        let has_more = page.len() > limit as usize;
        page.truncate(limit as usize);
        let next_cursor = has_more
            .then(|| page.last().map(|p| Self::format_cursor(p.to_cursor())))
            .flatten();
        Ok(tx.commit(Json(ProjectPageJson::new(page, next_cursor))).await?)
    }

    async fn create_project(
        State(db): State<Db>,
        State(chat): State<Chat>,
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
        let id = chat
            .projects
            .create(&mut tx, input)
            .await
            .map_err(|err| match err {
                CreateProjectError::Forbidden => ApiError::Forbidden,
                CreateProjectError::NameTaken => ApiError::Conflict {
                    code: "project_name_taken",
                },
                CreateProjectError::Database(err) => err.into(),
            })?;
        let detail = Self::load_detail(&chat, &mut tx, id).await?;
        Ok(tx
            .commit((StatusCode::CREATED, Json(ProjectDetailJson::from(detail))))
            .await?)
    }

    async fn show_project(
        State(db): State<Db>,
        State(chat): State<Chat>,
        CurrentActor { actor, .. }: CurrentActor,
        Path(id): Path<Uuid>,
    ) -> Result<Committed<Json<ProjectDetailJson>>, ApiError> {
        let mut tx = db.read(actor).await?;
        let detail = Self::load_detail(&chat, &mut tx, ProjectId(id)).await?;
        Ok(tx.commit(Json(ProjectDetailJson::from(detail))).await?)
    }

    async fn update_project(
        State(db): State<Db>,
        State(chat): State<Chat>,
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
        chat.projects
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
        let detail = Self::load_detail(&chat, &mut tx, id).await?;
        Ok(tx.commit(Json(ProjectDetailJson::from(detail))).await?)
    }

    async fn delete_project(
        State(db): State<Db>,
        State(chat): State<Chat>,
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
        let deleted = chat
            .projects
            .delete(&mut tx, ProjectId(id), conversations)
            .await
            .map_err(|err| match err {
                DeleteProjectError::NotFound => ApiError::NotFound,
                DeleteProjectError::Forbidden => ApiError::Forbidden,
                DeleteProjectError::Database(err) => err.into(),
            })?;
        let committed = tx.commit(StatusCode::NO_CONTENT).await?;
        for conversation_id in deleted {
            if let Some(generation) = chat.generations.get(conversation_id) {
                generation.cancel();
            }
        }
        Ok(committed)
    }

    async fn load_detail(chat: &Chat, tx: &mut Tx, id: ProjectId) -> Result<ProjectDetail, ApiError> {
        chat.projects.get_detail(tx, id).await.map_err(|err| match err {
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

    fn format_cursor(cursor: ProjectCursor) -> String {
        format!("{}_{}", cursor.last_activity_at.timestamp_micros(), cursor.id)
    }

    fn parse_cursor(raw: &str) -> Result<ProjectCursor, ApiError> {
        let invalid = || ApiError::BadRequest {
            code: "invalid_cursor",
        };
        let (micros, id) = raw.split_once('_').ok_or_else(invalid)?;
        let micros: i64 = micros.parse().map_err(|_| invalid())?;
        Ok(ProjectCursor {
            last_activity_at: DateTime::from_timestamp_micros(micros).ok_or_else(invalid)?,
            id: ProjectId(id.parse().map_err(|_| invalid())?),
        })
    }
}
