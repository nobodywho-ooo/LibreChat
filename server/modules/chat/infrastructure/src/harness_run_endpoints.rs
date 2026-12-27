use std::time::{Duration, Instant};

use axum::extract::{FromRef, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use chat_application::ReportHarnessRunError;
use chat_domain::{HarnessResult, HarnessRunId};
use serde::Deserialize;
use serde_json::{Value, json};
use shared_application::{Committed, Db, Tx};
use shared_domain::Actor;
use shared_infrastructure::ApiError;
use uuid::Uuid;

use crate::Chat;

const TOKEN_HEADER: &str = "x-harness-token";
const MAX_WAIT: Duration = Duration::from_secs(30);
const ANSWER_POLL: Duration = Duration::from_millis(500);

pub struct HarnessRunEndpoints;

#[derive(Deserialize)]
struct ProgressBody {
    phase: String,
    progress: Option<u8>,
}

#[derive(Deserialize)]
struct AskBody {
    question: String,
}

#[derive(Deserialize)]
struct AnswerQuery {
    wait: Option<u64>,
}

#[derive(Deserialize)]
struct FinishBody {
    summary: String,
    #[serde(default)]
    outputs: Vec<String>,
    #[serde(default)]
    open_questions: Vec<String>,
}

#[derive(Deserialize)]
struct FailBody {
    error: String,
}

impl HarnessRunEndpoints {
    pub fn build_router<S>() -> Router<S>
    where
        S: Clone + Send + Sync + 'static,
        Db: FromRef<S>,
        Chat: FromRef<S>,
    {
        Router::new()
            .route("/harness-runs/{id}", get(Self::show_run))
            .route("/harness-runs/{id}/progress", post(Self::record_progress))
            .route("/harness-runs/{id}/ask", post(Self::ask))
            .route("/harness-runs/{id}/answer", get(Self::wait_for_answer))
            .route("/harness-runs/{id}/finish", post(Self::finish))
            .route("/harness-runs/{id}/fail", post(Self::fail))
    }

    async fn show_run(
        State(db): State<Db>,
        State(chat): State<Chat>,
        Path(id): Path<Uuid>,
        headers: HeaderMap,
    ) -> Result<Committed<Json<Value>>, ApiError> {
        let id = HarnessRunId(id);
        let mut tx = Self::authorize(&db, &chat, id, &headers).await?;
        let run = chat
            .harness_runs
            .find(&mut tx, id)
            .await?
            .ok_or(ApiError::NotFound)?;
        let inputs: Value = serde_json::from_str(run.inputs()).map_err(anyhow::Error::from)?;
        let body = json!({ "id": id.to_string(), "harness": run.harness(), "inputs": inputs });
        Ok(tx.commit(Json(body)).await?)
    }

    async fn record_progress(
        State(db): State<Db>,
        State(chat): State<Chat>,
        Path(id): Path<Uuid>,
        headers: HeaderMap,
        Json(body): Json<ProgressBody>,
    ) -> Result<Committed<StatusCode>, ApiError> {
        let id = HarnessRunId(id);
        let mut tx = Self::authorize(&db, &chat, id, &headers).await?;
        chat.harness_runs
            .record_progress(&mut tx, id, body.phase, body.progress)
            .await
            .map_err(Self::to_api_error)?;
        Ok(tx.commit(StatusCode::NO_CONTENT).await?)
    }

    async fn ask(
        State(db): State<Db>,
        State(chat): State<Chat>,
        Path(id): Path<Uuid>,
        headers: HeaderMap,
        Json(body): Json<AskBody>,
    ) -> Result<Committed<StatusCode>, ApiError> {
        let id = HarnessRunId(id);
        let mut tx = Self::authorize(&db, &chat, id, &headers).await?;
        chat.harness_runs
            .ask(&mut tx, id, body.question)
            .await
            .map_err(Self::to_api_error)?;
        Ok(tx.commit(StatusCode::NO_CONTENT).await?)
    }

    // Holds the request until the user answers or the wait runs out; the harness then asks again.
    async fn wait_for_answer(
        State(db): State<Db>,
        State(chat): State<Chat>,
        Path(id): Path<Uuid>,
        Query(query): Query<AnswerQuery>,
        headers: HeaderMap,
    ) -> Result<Committed<Json<Value>>, ApiError> {
        let id = HarnessRunId(id);
        let wait = query
            .wait
            .map_or(Duration::ZERO, Duration::from_secs)
            .min(MAX_WAIT);
        let deadline = Instant::now() + wait;
        loop {
            let mut tx = Self::authorize(&db, &chat, id, &headers).await?;
            let answer = chat
                .harness_runs
                .take_answer(&mut tx, id)
                .await
                .map_err(Self::to_api_error)?;
            if answer.is_some() || Instant::now() >= deadline {
                return Ok(tx.commit(Json(json!({ "answer": answer }))).await?);
            }
            tx.commit(()).await?.into_inner();
            tokio::time::sleep(ANSWER_POLL).await;
        }
    }

    async fn finish(
        State(db): State<Db>,
        State(chat): State<Chat>,
        Path(id): Path<Uuid>,
        headers: HeaderMap,
        Json(body): Json<FinishBody>,
    ) -> Result<Committed<StatusCode>, ApiError> {
        let id = HarnessRunId(id);
        let mut tx = Self::authorize(&db, &chat, id, &headers).await?;
        let result = HarnessResult {
            summary: body.summary,
            outputs: body.outputs,
            open_questions: body.open_questions,
        };
        chat.harness_runs
            .finish(&mut tx, id, result)
            .await
            .map_err(Self::to_api_error)?;
        Ok(tx.commit(StatusCode::NO_CONTENT).await?)
    }

    async fn fail(
        State(db): State<Db>,
        State(chat): State<Chat>,
        Path(id): Path<Uuid>,
        headers: HeaderMap,
        Json(body): Json<FailBody>,
    ) -> Result<Committed<StatusCode>, ApiError> {
        let id = HarnessRunId(id);
        let mut tx = Self::authorize(&db, &chat, id, &headers).await?;
        chat.harness_runs
            .fail(&mut tx, id, body.error)
            .await
            .map_err(Self::to_api_error)?;
        Ok(tx.commit(StatusCode::NO_CONTENT).await?)
    }

    // The harness process acts as the system; its run token is all it can show.
    async fn authorize(db: &Db, chat: &Chat, id: HarnessRunId, headers: &HeaderMap) -> Result<Tx, ApiError> {
        let token = headers
            .get(TOKEN_HEADER)
            .and_then(|value| value.to_str().ok())
            .ok_or(ApiError::NotFound)?;
        let mut tx = db.write(Actor::System).await?;
        if !chat.harness_runs.verify_token(&mut tx, id, token).await? {
            return Err(ApiError::NotFound);
        }
        Ok(tx)
    }

    fn to_api_error(err: ReportHarnessRunError) -> ApiError {
        match err {
            ReportHarnessRunError::NotFound => ApiError::NotFound,
            ReportHarnessRunError::Rejected(_) => ApiError::Conflict {
                code: "harness_run_state",
            },
            ReportHarnessRunError::Database(err) => err.into(),
        }
    }
}
