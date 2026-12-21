use audit_application::ListAuditEntriesError;
use axum::extract::{FromRef, Path, State};
use axum::routing::get;
use axum::{Json, Router};
use shared_application::{Committed, Db};
use shared_domain::ProjectId;
use shared_infrastructure::{ApiError, Authenticator, CurrentActor, PageQuery};
use uuid::Uuid;

use crate::Audit;
use crate::audit_json::AuditPageJson;

pub struct AuditEndpoints;

impl AuditEndpoints {
    pub fn build_router<S>() -> Router<S>
    where
        S: Authenticator,
        Db: FromRef<S>,
        Audit: FromRef<S>,
    {
        Router::new().route("/projects/{id}/audit-log", get(Self::list_project_entries))
    }

    async fn list_project_entries(
        State(db): State<Db>,
        State(audit): State<Audit>,
        CurrentActor { actor, .. }: CurrentActor,
        Path(id): Path<Uuid>,
        PageQuery(page): PageQuery,
    ) -> Result<Committed<Json<AuditPageJson>>, ApiError> {
        let mut tx = db.read(actor).await?;
        let page = audit
            .list_by_project(&mut tx, ProjectId(id), page)
            .await
            .map_err(|err| match err {
                ListAuditEntriesError::NotFound => ApiError::NotFound,
                ListAuditEntriesError::Database(err) => err.into(),
            })?;
        Ok(tx.commit(Json(AuditPageJson::new(page))).await?)
    }
}
