use std::time::{Duration, Instant};

use axum::extract::{FromRef, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use chat_application::{
    AnswerHarnessRunError, CancelHarnessRunError, HarnessCompletion, HarnessRunView, HarnessRuntime as _,
    HarnessWatchers, ReportHarnessRunError, RunHarnessToolError,
};
use chat_domain::{
    ConversationId, HarnessCall, HarnessCallKind, HarnessMessageKind, HarnessResult, HarnessRun,
    HarnessRunId, HarnessState, ToolOutcome,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use shared_application::{Committed, Db, Tx};
use shared_domain::{Actor, ProjectId};
use shared_infrastructure::{ApiError, Authenticator, CurrentActor};
use uuid::Uuid;

use crate::external::ToolCallParser;
use crate::repositories::ToolOutputJson;
use crate::{Chat, UserEvent};

const TOKEN_HEADER: &str = "x-harness-token";
const MAX_WAIT: Duration = Duration::from_secs(30);
const ANSWER_POLL: Duration = Duration::from_millis(500);

pub struct HarnessRunEndpoints;

const SANDBOX_WORKSPACE: &str = "/workspace/";

#[derive(Deserialize)]
struct ProgressBody {
    phase: String,
    progress: Option<u8>,
    #[serde(default)]
    detail: Option<String>,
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

#[derive(Deserialize, Serialize)]
struct ModelBody {
    system: Option<String>,
    prompt: String,
    schema: Option<Value>,
}

#[derive(Deserialize)]
struct ViewerAnswerBody {
    text: String,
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
            .route("/harness-runs/{id}/llm", post(Self::call_model))
            .route("/harness-runs/{id}/tools/{name}", post(Self::call_tool))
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
            .record_progress(&mut tx, id, body.phase, body.progress, body.detail)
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
        let watchers = chat.harness_runs.list_watchers(&mut tx, id).await?;
        let committed = tx.commit(StatusCode::NO_CONTENT).await?;
        Self::publish_change(&chat, watchers);
        Ok(committed)
    }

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
        let watchers = chat.harness_runs.list_watchers(&mut tx, id).await?;
        let committed = tx.commit(StatusCode::NO_CONTENT).await?;
        Self::publish_change(&chat, watchers);
        Ok(committed)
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
        let watchers = chat.harness_runs.list_watchers(&mut tx, id).await?;
        let committed = tx.commit(StatusCode::NO_CONTENT).await?;
        Self::publish_change(&chat, watchers);
        Ok(committed)
    }

    pub fn build_viewer_router<S>() -> Router<S>
    where
        S: Authenticator,
        Db: FromRef<S>,
        Chat: FromRef<S>,
    {
        Router::new()
            .route(
                "/conversations/{conversation_id}/harness-runs",
                get(Self::list_for_viewer),
            )
            .route(
                "/projects/{project_id}/harnesses",
                get(Self::list_project_harnesses),
            )
            .route(
                "/conversations/{conversation_id}/harness-runs/{run_id}/answer",
                post(Self::answer_for_viewer),
            )
            .route(
                "/conversations/{conversation_id}/harness-runs/{run_id}/cancel",
                post(Self::cancel_for_viewer),
            )
    }

    async fn list_for_viewer(
        State(db): State<Db>,
        State(chat): State<Chat>,
        CurrentActor { actor, .. }: CurrentActor,
        Path(conversation_id): Path<Uuid>,
    ) -> Result<Committed<Json<Value>>, ApiError> {
        let mut tx = db.read(actor).await?;
        let runs = chat
            .harness_runs
            .list_for_reader(&mut tx, ConversationId(conversation_id))
            .await?
            .ok_or(ApiError::NotFound)?;
        let runs: Vec<Value> = runs.iter().map(Self::serialize_view).collect();
        Ok(tx.commit(Json(json!({ "runs": runs }))).await?)
    }

    async fn list_project_harnesses(
        State(db): State<Db>,
        State(chat): State<Chat>,
        CurrentActor { actor, .. }: CurrentActor,
        Path(project_id): Path<Uuid>,
    ) -> Result<Committed<Json<Value>>, ApiError> {
        let mut tx = db.read(actor).await?;
        let latest = chat
            .harness_runs
            .list_latest_in_project(&mut tx, ProjectId(project_id))
            .await?
            .ok_or(ApiError::NotFound)?;
        let specs = match &chat.harness_runtime {
            Some(runtime) => runtime.list_harnesses().await,
            None => Vec::new(),
        };
        let harnesses: Vec<Value> = specs
            .iter()
            .map(|spec| {
                let last_run = latest.iter().find(|run| run.harness == spec.name).map(|run| {
                    json!({
                        "state": Self::name_state(run.state),
                        "at": run.updated_at,
                    })
                });
                json!({
                    "name": spec.name,
                    "description": spec.description,
                    "tools": spec.allowed_tools,
                    "lastRun": last_run,
                })
            })
            .collect();
        Ok(tx.commit(Json(json!({ "harnesses": harnesses }))).await?)
    }

    fn name_state(state: HarnessState) -> &'static str {
        match state {
            HarnessState::Running => "running",
            HarnessState::WaitingForAnswer => "waiting_for_answer",
            HarnessState::Done => "done",
            HarnessState::Failed => "failed",
            HarnessState::Cancelled => "cancelled",
        }
    }

    async fn answer_for_viewer(
        State(db): State<Db>,
        State(chat): State<Chat>,
        CurrentActor { actor, .. }: CurrentActor,
        Path((conversation_id, run_id)): Path<(Uuid, Uuid)>,
        Json(body): Json<ViewerAnswerBody>,
    ) -> Result<Committed<StatusCode>, ApiError> {
        let text = body.text.trim();
        if text.is_empty() {
            return Err(ApiError::BadRequest { code: "empty_answer" });
        }
        let mut tx = db.write(actor).await?;
        chat.harness_runs
            .answer_for_participant(
                &mut tx,
                ConversationId(conversation_id),
                HarnessRunId(run_id),
                text.to_owned(),
            )
            .await
            .map_err(|err| match err {
                AnswerHarnessRunError::NotFound => ApiError::NotFound,
                AnswerHarnessRunError::Rejected(_) => ApiError::Conflict {
                    code: "harness_run_state",
                },
                AnswerHarnessRunError::Database(err) => err.into(),
            })?;
        let watchers = chat
            .harness_runs
            .list_watchers(&mut tx, HarnessRunId(run_id))
            .await?;
        let committed = tx.commit(StatusCode::NO_CONTENT).await?;
        Self::publish_change(&chat, watchers);
        Ok(committed)
    }

    fn serialize_view(view: &HarnessRunView) -> Value {
        let mut run = Self::serialize_run(&view.run);
        run["startedBy"] = json!(view.started_by_name);
        run["startedAt"] = json!(view.started_at);
        run["updatedAt"] = json!(view.updated_at);
        run["messages"] = view
            .messages
            .iter()
            .map(|message| {
                let kind = match message.kind {
                    HarnessMessageKind::Step => "step",
                    HarnessMessageKind::Question => "question",
                    HarnessMessageKind::Answer => "answer",
                    HarnessMessageKind::Finished => "finished",
                    HarnessMessageKind::Failed => "failed",
                    HarnessMessageKind::Cancelled => "cancelled",
                };
                json!({
                    "kind": kind,
                    "text": message.text,
                    "author": message.author_name,
                    "detail": message.detail,
                    "at": message.created_at,
                })
            })
            .collect();
        run
    }

    async fn cancel_for_viewer(
        State(db): State<Db>,
        State(chat): State<Chat>,
        CurrentActor { actor, .. }: CurrentActor,
        Path((conversation_id, run_id)): Path<(Uuid, Uuid)>,
    ) -> Result<Committed<Json<Value>>, ApiError> {
        let mut tx = db.write(actor).await?;
        let run = chat
            .harness_runs
            .cancel_for_participant(&mut tx, ConversationId(conversation_id), HarnessRunId(run_id))
            .await
            .map_err(|err| match err {
                CancelHarnessRunError::NotFound => ApiError::NotFound,
                CancelHarnessRunError::Rejected(_) => ApiError::Conflict {
                    code: "harness_run_state",
                },
                CancelHarnessRunError::Database(err) => err.into(),
            })?;
        let watchers = chat.harness_runs.list_watchers(&mut tx, run.id()).await?;
        let committed = tx.commit(Json(Self::serialize_run(&run))).await?;
        Self::publish_change(&chat, watchers);
        if let Some(runtime) = &chat.harness_runtime {
            runtime.stop_process(run.project_id(), run.id()).await;
        }
        Ok(committed)
    }

    fn publish_change(chat: &Chat, watchers: HarnessWatchers) {
        if let Some(conversation) = watchers.conversation {
            chat.events.publish(
                watchers.users,
                &UserEvent::HarnessChanged {
                    conversation_id: conversation.0,
                },
            );
        }
    }

    fn serialize_run(run: &HarnessRun) -> Value {
        let status = run.to_status();
        let state = Self::name_state(status.state);
        let result = run.result().map(|result| {
            let files: Vec<&str> = result
                .outputs
                .iter()
                .filter_map(|output| output.strip_prefix(SANDBOX_WORKSPACE))
                .filter(|path| !path.is_empty())
                .collect();
            json!({
                "summary": result.summary,
                "outputs": result.outputs,
                "files": files,
                "openQuestions": result.open_questions,
            })
        });
        json!({
            "id": run.id().to_string(),
            "harness": run.harness(),
            "projectId": run.project_id().to_string(),
            "state": state,
            "phase": status.phase,
            "progress": status.progress,
            "question": status.question,
            "error": status.error,
            "result": result,
        })
    }

    async fn call_model(
        State(db): State<Db>,
        State(chat): State<Chat>,
        Path(id): Path<Uuid>,
        headers: HeaderMap,
        Json(body): Json<ModelBody>,
    ) -> Result<Committed<Json<Value>>, ApiError> {
        let id = HarnessRunId(id);
        Self::load_run(&db, &chat, id, &headers).await?;
        let input = serde_json::to_string(&body).map_err(anyhow::Error::from)?;
        let started_at = Utc::now();
        let answer = {
            let _slot = chat
                .harness_model_calls
                .acquire()
                .await
                .map_err(anyhow::Error::from)?;
            chat.harness_tools
                .complete(HarnessCompletion {
                    system: body.system,
                    prompt: body.prompt,
                    schema: body.schema.map(|schema| schema.to_string()),
                })
                .await
        };
        let outcome = answer
            .as_ref()
            .map(|text| json!({ "text": text }).to_string())
            .map_err(ToString::to_string);
        let call = HarnessCall::new(id, HarnessCallKind::Llm, "llm".to_owned(), input, outcome);
        let tx = Self::record_call(&db, &chat, &call, started_at).await?;
        match answer {
            Ok(text) => Ok(tx.commit(Json(json!({ "text": text }))).await?),
            Err(err) => {
                tracing::warn!(error = %err, run = %id, "a harness model call failed");
                tx.commit(()).await?.into_inner();
                Err(ApiError::BadGateway)
            }
        }
    }

    async fn call_tool(
        State(db): State<Db>,
        State(chat): State<Chat>,
        Path((id, name)): Path<(Uuid, String)>,
        headers: HeaderMap,
        Json(arguments): Json<Value>,
    ) -> Result<Committed<Json<Value>>, ApiError> {
        let id = HarnessRunId(id);
        let run = Self::load_run(&db, &chat, id, &headers).await?;
        let request =
            ToolCallParser::parse(&name, &arguments.to_string()).map_err(|_| ApiError::BadRequest {
                code: "invalid_tool_call",
            })?;
        let result = chat
            .harness_tools
            .run_tool(&run, &request)
            .await
            .map_err(|RunHarnessToolError::NotAllowed(_)| ApiError::Forbidden)?;
        let mut tx = db.write(Actor::System).await?;
        for recorded in &result.calls {
            let (_, input) = ToolCallParser::to_arguments(&recorded.request);
            let output = Self::to_tool_response(&recorded.outcome, &recorded.text);
            let call = HarnessCall::new(
                id,
                HarnessCallKind::Tool,
                recorded.name.to_owned(),
                input.to_string(),
                Ok(output.to_string()),
            );
            chat.harness_runs
                .record_call(&mut tx, &call, recorded.started_at, recorded.finished_at)
                .await?;
        }
        let response = Self::to_tool_response(&result.outcome, &result.text);
        Ok(tx.commit(Json(response)).await?)
    }

    fn to_tool_response(outcome: &ToolOutcome, text: &str) -> Value {
        let (failed, output) = match outcome {
            ToolOutcome::Succeeded(output) => {
                (false, serde_json::to_value(ToolOutputJson::from(output)).ok())
            }
            ToolOutcome::Failed => (true, None),
        };
        json!({ "text": text, "failed": failed, "output": output })
    }

    async fn load_run(
        db: &Db,
        chat: &Chat,
        id: HarnessRunId,
        headers: &HeaderMap,
    ) -> Result<HarnessRun, ApiError> {
        let mut tx = Self::authorize(db, chat, id, headers).await?;
        let run = chat
            .harness_runs
            .find(&mut tx, id)
            .await?
            .ok_or(ApiError::NotFound)?;
        Ok(tx.commit(run).await?.into_inner())
    }

    async fn record_call(
        db: &Db,
        chat: &Chat,
        call: &HarnessCall,
        started_at: DateTime<Utc>,
    ) -> Result<Tx, ApiError> {
        let mut tx = db.write(Actor::System).await?;
        chat.harness_runs
            .record_call(&mut tx, call, started_at, Utc::now())
            .await?;
        Ok(tx)
    }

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
