use chat_application::{HarnessRunRepository, HarnessRunToken};
use chat_domain::{
    ConversationId, HarnessCall, HarnessCallKind, HarnessResult, HarnessRun, HarnessRunId, HarnessRunParts,
    HarnessState,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use shared_application::{DbError, Tx};
use shared_domain::{ProjectId, UserId};
use uuid::Uuid;

#[derive(Clone, Copy, Default)]
pub struct PgHarnessRunRepository;

#[derive(Debug, Clone, Copy, sqlx::Type)]
#[sqlx(type_name = "harness_run_status", rename_all = "snake_case")]
enum StatusRow {
    Running,
    WaitingForAnswer,
    Done,
    Failed,
}

impl From<HarnessState> for StatusRow {
    fn from(state: HarnessState) -> Self {
        match state {
            HarnessState::Running => Self::Running,
            HarnessState::WaitingForAnswer => Self::WaitingForAnswer,
            HarnessState::Done => Self::Done,
            HarnessState::Failed => Self::Failed,
        }
    }
}

impl From<StatusRow> for HarnessState {
    fn from(status: StatusRow) -> Self {
        match status {
            StatusRow::Running => Self::Running,
            StatusRow::WaitingForAnswer => Self::WaitingForAnswer,
            StatusRow::Done => Self::Done,
            StatusRow::Failed => Self::Failed,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct ResultJson {
    summary: String,
    outputs: Vec<String>,
    open_questions: Vec<String>,
}

impl From<&HarnessResult> for ResultJson {
    fn from(result: &HarnessResult) -> Self {
        Self {
            summary: result.summary.clone(),
            outputs: result.outputs.clone(),
            open_questions: result.open_questions.clone(),
        }
    }
}

impl From<ResultJson> for HarnessResult {
    fn from(result: ResultJson) -> Self {
        Self {
            summary: result.summary,
            outputs: result.outputs,
            open_questions: result.open_questions,
        }
    }
}

struct HarnessRunRow {
    id: Uuid,
    conversation_id: Uuid,
    project_id: Uuid,
    started_by: Uuid,
    harness: String,
    inputs: String,
    allowed_tools: Vec<String>,
    status: StatusRow,
    phase: String,
    progress: Option<i16>,
    question: Option<String>,
    answer: Option<String>,
    result: Option<Value>,
    error: Option<String>,
}

impl TryFrom<HarnessRunRow> for HarnessRun {
    type Error = DbError;

    fn try_from(row: HarnessRunRow) -> Result<Self, Self::Error> {
        let result = row
            .result
            .map(serde_json::from_value::<ResultJson>)
            .transpose()
            .map_err(|err| sqlx::Error::Decode(err.into()))?;
        Ok(HarnessRun::restore(HarnessRunParts {
            id: HarnessRunId(row.id),
            conversation_id: ConversationId(row.conversation_id),
            project_id: ProjectId(row.project_id),
            started_by: UserId(row.started_by),
            harness: row.harness,
            inputs: row.inputs,
            allowed_tools: row.allowed_tools,
            status: row.status.into(),
            phase: row.phase,
            progress: row.progress.and_then(|progress| u8::try_from(progress).ok()),
            question: row.question,
            answer: row.answer,
            result: result.map(Into::into),
            error: row.error,
        }))
    }
}

impl PgHarnessRunRepository {
    fn to_result_json(run: &HarnessRun) -> Result<Option<Value>, DbError> {
        run.result()
            .map(|result| serde_json::to_value(ResultJson::from(result)))
            .transpose()
            .map_err(|err| sqlx::Error::Encode(err.into()).into())
    }
}

#[derive(Debug, Clone, Copy, sqlx::Type)]
#[sqlx(type_name = "harness_call_kind", rename_all = "snake_case")]
enum CallKindRow {
    Llm,
    Tool,
}

impl From<HarnessCallKind> for CallKindRow {
    fn from(kind: HarnessCallKind) -> Self {
        match kind {
            HarnessCallKind::Llm => Self::Llm,
            HarnessCallKind::Tool => Self::Tool,
        }
    }
}

impl HarnessRunRepository for PgHarnessRunRepository {
    async fn insert(&self, tx: &mut Tx, run: &HarnessRun) -> Result<HarnessRunToken, DbError> {
        let parts = run.parts();
        let token = sqlx::query_scalar!(
            r#"WITH token AS (SELECT gen_random_bytes(32) AS raw)
               INSERT INTO harness_runs
                   (id, conversation_id, project_id, started_by, harness, inputs, allowed_tools, status, token_hash)
               SELECT $1, $2, $3, $4, $5, $6::text::jsonb, $7, $8, digest(token.raw, 'sha256') FROM token
               RETURNING (SELECT encode(raw, 'hex') FROM token) AS "token!""#,
            parts.id.0,
            parts.conversation_id.0,
            parts.project_id.0,
            parts.started_by.0,
            parts.harness,
            parts.inputs,
            &parts.allowed_tools,
            StatusRow::from(parts.status) as StatusRow,
        )
        .fetch_one(tx.conn())
        .await?;
        Ok(HarnessRunToken(token))
    }

    async fn check_token(&self, tx: &mut Tx, id: HarnessRunId, token: &str) -> Result<bool, DbError> {
        let matches = sqlx::query_scalar!(
            r#"SELECT EXISTS (
                   SELECT 1 FROM harness_runs
                   WHERE id = $1 AND $2 ~ '^[0-9a-f]{64}$' AND token_hash = digest(decode($2, 'hex'), 'sha256')
               ) AS "matches!""#,
            id.0,
            token,
        )
        .fetch_one(tx.conn())
        .await?;
        Ok(matches)
    }

    async fn find(&self, tx: &mut Tx, id: HarnessRunId) -> Result<Option<HarnessRun>, DbError> {
        let row = sqlx::query_as!(
            HarnessRunRow,
            r#"SELECT id, conversation_id, project_id, started_by, harness, inputs::text AS "inputs!",
                      allowed_tools, status AS "status: StatusRow", phase, progress, question, answer, result, error
               FROM harness_runs WHERE id = $1"#,
            id.0,
        )
        .fetch_optional(tx.conn())
        .await?;
        row.map(HarnessRun::try_from).transpose()
    }

    async fn find_for_update(&self, tx: &mut Tx, id: HarnessRunId) -> Result<Option<HarnessRun>, DbError> {
        let row = sqlx::query_as!(
            HarnessRunRow,
            r#"SELECT id, conversation_id, project_id, started_by, harness, inputs::text AS "inputs!",
                      allowed_tools, status AS "status: StatusRow", phase, progress, question, answer, result, error
               FROM harness_runs WHERE id = $1 FOR UPDATE"#,
            id.0,
        )
        .fetch_optional(tx.conn())
        .await?;
        row.map(HarnessRun::try_from).transpose()
    }

    async fn update(&self, tx: &mut Tx, run: &HarnessRun) -> Result<(), DbError> {
        let parts = run.parts();
        sqlx::query!(
            "UPDATE harness_runs
             SET status = $2, phase = $3, progress = $4, question = $5, answer = $6, result = $7, error = $8
             WHERE id = $1",
            parts.id.0,
            StatusRow::from(parts.status) as StatusRow,
            parts.phase,
            parts.progress.map(i16::from),
            parts.question,
            parts.answer,
            Self::to_result_json(run)?,
            parts.error,
        )
        .execute(tx.conn())
        .await?;
        Ok(())
    }

    async fn insert_call(
        &self,
        tx: &mut Tx,
        call: &HarnessCall,
        started_at: DateTime<Utc>,
        finished_at: DateTime<Utc>,
    ) -> Result<(), DbError> {
        let (output, error) = match &call.outcome {
            Ok(output) => (Some(output.as_str()), None),
            Err(error) => (None, Some(error.as_str())),
        };
        sqlx::query!(
            "INSERT INTO harness_run_calls (id, run_id, kind, name, input, output, error, started_at, finished_at)
             VALUES ($1, $2, $3, $4, $5::text::jsonb, $6::text::jsonb, $7, $8, $9)",
            call.id,
            call.run.0,
            CallKindRow::from(call.kind) as CallKindRow,
            call.name,
            call.input,
            output,
            error,
            started_at,
            finished_at,
        )
        .execute(tx.conn())
        .await?;
        Ok(())
    }
}
