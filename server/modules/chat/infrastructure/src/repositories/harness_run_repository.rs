use std::collections::HashMap;

use chat_application::{
    HarnessMessageView, HarnessRunRepository, HarnessRunToken, HarnessRunView, LatestHarnessRun,
};
use chat_domain::{
    ConversationId, HarnessCall, HarnessCallKind, HarnessMessage, HarnessMessageKind, HarnessResult,
    HarnessRun, HarnessRunId, HarnessRunParts, HarnessState,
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
pub(super) enum StatusRow {
    Running,
    WaitingForAnswer,
    Done,
    Failed,
    Cancelled,
}

impl From<HarnessState> for StatusRow {
    fn from(state: HarnessState) -> Self {
        match state {
            HarnessState::Running => Self::Running,
            HarnessState::WaitingForAnswer => Self::WaitingForAnswer,
            HarnessState::Done => Self::Done,
            HarnessState::Failed => Self::Failed,
            HarnessState::Cancelled => Self::Cancelled,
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
            StatusRow::Cancelled => Self::Cancelled,
        }
    }
}

#[derive(Debug, Clone, Copy, sqlx::Type)]
#[sqlx(type_name = "harness_message_kind", rename_all = "snake_case")]
enum MessageKindRow {
    Step,
    Question,
    Answer,
    Finished,
    Failed,
    Cancelled,
}

impl From<HarnessMessageKind> for MessageKindRow {
    fn from(kind: HarnessMessageKind) -> Self {
        match kind {
            HarnessMessageKind::Step => Self::Step,
            HarnessMessageKind::Question => Self::Question,
            HarnessMessageKind::Answer => Self::Answer,
            HarnessMessageKind::Finished => Self::Finished,
            HarnessMessageKind::Failed => Self::Failed,
            HarnessMessageKind::Cancelled => Self::Cancelled,
        }
    }
}

impl From<MessageKindRow> for HarnessMessageKind {
    fn from(kind: MessageKindRow) -> Self {
        match kind {
            MessageKindRow::Step => Self::Step,
            MessageKindRow::Question => Self::Question,
            MessageKindRow::Answer => Self::Answer,
            MessageKindRow::Finished => Self::Finished,
            MessageKindRow::Failed => Self::Failed,
            MessageKindRow::Cancelled => Self::Cancelled,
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
                   WHERE id = $1 AND status IN ('running', 'waiting_for_answer')
                     AND $2 ~ '^[0-9a-f]{64}$' AND token_hash = digest(decode($2, 'hex'), 'sha256')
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

    async fn list_active(
        &self,
        tx: &mut Tx,
        started_before: DateTime<Utc>,
    ) -> Result<Vec<HarnessRun>, DbError> {
        let rows = sqlx::query_as!(
            HarnessRunRow,
            r#"SELECT id, conversation_id, project_id, started_by, harness, inputs::text AS "inputs!",
                      allowed_tools, status AS "status: StatusRow", phase, progress, question, answer, result, error
               FROM harness_runs
               WHERE status IN ('running', 'waiting_for_answer') AND created_at < $1
               ORDER BY created_at"#,
            started_before,
        )
        .fetch_all(tx.conn())
        .await?;
        rows.into_iter().map(HarnessRun::try_from).collect()
    }

    async fn insert_message(
        &self,
        tx: &mut Tx,
        run: HarnessRunId,
        message: &HarnessMessage,
    ) -> Result<(), DbError> {
        sqlx::query!(
            "INSERT INTO harness_run_messages (id, run_id, kind, text, author, detail) VALUES ($1, $2, $3, $4, $5, $6)",
            Uuid::now_v7(),
            run.0,
            MessageKindRow::from(message.kind) as MessageKindRow,
            message.text,
            message.author.map(|author| author.0),
            message.detail,
        )
        .execute(tx.conn())
        .await?;
        Ok(())
    }

    async fn update_last_step_detail(
        &self,
        tx: &mut Tx,
        run: HarnessRunId,
        detail: &str,
    ) -> Result<(), DbError> {
        sqlx::query!(
            r#"UPDATE harness_run_messages SET detail = $2
               WHERE id = (
                   SELECT id FROM harness_run_messages
                   WHERE run_id = $1 AND kind = 'step'
                   ORDER BY created_at DESC, id DESC
                   LIMIT 1
               )"#,
            run.0,
            detail,
        )
        .execute(tx.conn())
        .await?;
        Ok(())
    }

    async fn list_latest_by_project(
        &self,
        tx: &mut Tx,
        project: ProjectId,
    ) -> Result<Vec<LatestHarnessRun>, DbError> {
        let rows = sqlx::query!(
            r#"SELECT DISTINCT ON (harness) harness, status AS "status: StatusRow", updated_at
               FROM harness_runs
               WHERE project_id = $1
               ORDER BY harness, created_at DESC"#,
            project.0,
        )
        .fetch_all(tx.conn())
        .await?;
        Ok(rows
            .into_iter()
            .map(|row| LatestHarnessRun {
                harness: row.harness,
                state: row.status.into(),
                updated_at: row.updated_at,
            })
            .collect())
    }

    async fn list_views_by_conversation(
        &self,
        tx: &mut Tx,
        conversation: ConversationId,
    ) -> Result<Vec<HarnessRunView>, DbError> {
        let message_rows = sqlx::query!(
            r#"SELECT m.run_id, m.kind AS "kind: MessageKindRow", m.text, u.name AS "author_name?", m.detail, m.created_at
               FROM harness_run_messages m
               JOIN harness_runs r ON r.id = m.run_id
               LEFT JOIN users u ON u.id = m.author
               WHERE r.conversation_id = $1
               ORDER BY m.created_at, m.id"#,
            conversation.0,
        )
        .fetch_all(tx.conn())
        .await?;
        let mut messages: HashMap<Uuid, Vec<HarnessMessageView>> = HashMap::new();
        for row in message_rows {
            messages.entry(row.run_id).or_default().push(HarnessMessageView {
                kind: row.kind.into(),
                text: row.text,
                author_name: row.author_name,
                detail: row.detail,
                created_at: row.created_at,
            });
        }
        let rows = sqlx::query!(
            r#"SELECT r.id, r.conversation_id, r.project_id, r.started_by, r.harness, r.inputs::text AS "inputs!",
                      r.allowed_tools, r.status AS "status: StatusRow", r.phase, r.progress, r.question, r.answer,
                      r.result, r.error, r.created_at, r.updated_at, u.name AS started_by_name
               FROM harness_runs r
               JOIN users u ON u.id = r.started_by
               WHERE r.conversation_id = $1
               ORDER BY r.created_at"#,
            conversation.0,
        )
        .fetch_all(tx.conn())
        .await?;
        rows.into_iter()
            .map(|row| {
                let run = HarnessRun::try_from(HarnessRunRow {
                    id: row.id,
                    conversation_id: row.conversation_id,
                    project_id: row.project_id,
                    started_by: row.started_by,
                    harness: row.harness,
                    inputs: row.inputs,
                    allowed_tools: row.allowed_tools,
                    status: row.status,
                    phase: row.phase,
                    progress: row.progress,
                    question: row.question,
                    answer: row.answer,
                    result: row.result,
                    error: row.error,
                })?;
                Ok(HarnessRunView {
                    messages: messages.remove(&row.id).unwrap_or_default(),
                    run,
                    started_by_name: row.started_by_name,
                    started_at: row.created_at,
                    updated_at: row.updated_at,
                })
            })
            .collect()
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
