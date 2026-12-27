use chat_domain::{ConversationId, HarnessCall, HarnessResult, HarnessRun, HarnessRunError, HarnessRunId};
use chrono::{DateTime, Utc};
use shared_application::{DbError, Tx};
use shared_domain::{Actor, ProjectId, UserId};

use crate::{HarnessRunRepository, HarnessRunToken};

#[derive(Clone)]
pub struct HarnessRunService<R: HarnessRunRepository> {
    runs: R,
}

#[derive(Debug, Clone)]
pub struct StartHarnessRun {
    pub id: HarnessRunId,
    pub started_by: UserId,
    pub conversation_id: ConversationId,
    pub project_id: ProjectId,
    pub harness: String,
    pub inputs: String,
    pub allowed_tools: Vec<String>,
}

#[derive(Debug)]
pub struct StartedHarnessRun {
    pub run: HarnessRun,
    pub token: HarnessRunToken,
}

#[derive(Debug, thiserror::Error)]
pub enum StartHarnessRunError {
    #[error("forbidden")]
    Forbidden,
    #[error(transparent)]
    Database(#[from] DbError),
}

#[derive(Debug, thiserror::Error)]
pub enum AnswerHarnessRunError {
    #[error("harness run not found")]
    NotFound,
    #[error(transparent)]
    Rejected(#[from] HarnessRunError),
    #[error(transparent)]
    Database(#[from] DbError),
}

#[derive(Debug, thiserror::Error)]
pub enum ReportHarnessRunError {
    #[error("harness run not found")]
    NotFound,
    #[error(transparent)]
    Rejected(#[from] HarnessRunError),
    #[error(transparent)]
    Database(#[from] DbError),
}

impl<R: HarnessRunRepository> HarnessRunService<R> {
    pub fn new(runs: R) -> Self {
        Self { runs }
    }

    pub async fn start(
        &self,
        tx: &mut Tx,
        input: StartHarnessRun,
    ) -> Result<StartedHarnessRun, StartHarnessRunError> {
        let allowed = match tx.actor() {
            Actor::System => true,
            Actor::User { id, .. } => *id == input.started_by,
        };
        if !allowed {
            return Err(StartHarnessRunError::Forbidden);
        }
        let run = HarnessRun::start(
            input.id,
            input.conversation_id,
            input.project_id,
            input.started_by,
            input.harness,
            input.inputs,
            input.allowed_tools,
        );
        let token = self.runs.insert(tx, &run).await?;
        Ok(StartedHarnessRun { run, token })
    }

    pub async fn find(&self, tx: &mut Tx, id: HarnessRunId) -> Result<Option<HarnessRun>, DbError> {
        self.runs.find(tx, id).await
    }

    pub async fn record_call(
        &self,
        tx: &mut Tx,
        call: &HarnessCall,
        started_at: DateTime<Utc>,
        finished_at: DateTime<Utc>,
    ) -> Result<(), DbError> {
        self.runs.insert_call(tx, call, started_at, finished_at).await
    }

    pub async fn verify_token(&self, tx: &mut Tx, id: HarnessRunId, token: &str) -> Result<bool, DbError> {
        self.runs.check_token(tx, id, token).await
    }

    pub async fn find_in_conversation(
        &self,
        tx: &mut Tx,
        conversation_id: ConversationId,
        id: HarnessRunId,
    ) -> Result<Option<HarnessRun>, DbError> {
        let run = self.runs.find(tx, id).await?;
        Ok(run.filter(|run| run.conversation_id() == conversation_id))
    }

    pub async fn answer(
        &self,
        tx: &mut Tx,
        conversation_id: ConversationId,
        id: HarnessRunId,
        text: String,
    ) -> Result<(), AnswerHarnessRunError> {
        let mut run = self
            .runs
            .find_for_update(tx, id)
            .await?
            .filter(|run| run.conversation_id() == conversation_id)
            .ok_or(AnswerHarnessRunError::NotFound)?;
        run.answer(text)?;
        self.runs.update(tx, &run).await?;
        Ok(())
    }

    pub async fn record_progress(
        &self,
        tx: &mut Tx,
        id: HarnessRunId,
        phase: String,
        progress: Option<u8>,
    ) -> Result<(), ReportHarnessRunError> {
        self.change(tx, id, |run| run.record_progress(phase, progress))
            .await
    }

    pub async fn ask(
        &self,
        tx: &mut Tx,
        id: HarnessRunId,
        question: String,
    ) -> Result<(), ReportHarnessRunError> {
        self.change(tx, id, |run| run.ask(question)).await
    }

    pub async fn take_answer(
        &self,
        tx: &mut Tx,
        id: HarnessRunId,
    ) -> Result<Option<String>, ReportHarnessRunError> {
        let mut run = self
            .runs
            .find_for_update(tx, id)
            .await?
            .ok_or(ReportHarnessRunError::NotFound)?;
        let answer = run.take_answer();
        if answer.is_some() {
            self.runs.update(tx, &run).await?;
        }
        Ok(answer)
    }

    pub async fn finish(
        &self,
        tx: &mut Tx,
        id: HarnessRunId,
        result: HarnessResult,
    ) -> Result<(), ReportHarnessRunError> {
        self.change(tx, id, |run| run.finish(result)).await
    }

    pub async fn fail(
        &self,
        tx: &mut Tx,
        id: HarnessRunId,
        error: String,
    ) -> Result<(), ReportHarnessRunError> {
        self.change(tx, id, |run| run.fail(error)).await
    }

    async fn change(
        &self,
        tx: &mut Tx,
        id: HarnessRunId,
        apply: impl FnOnce(&mut HarnessRun) -> Result<(), HarnessRunError>,
    ) -> Result<(), ReportHarnessRunError> {
        let mut run = self
            .runs
            .find_for_update(tx, id)
            .await?
            .ok_or(ReportHarnessRunError::NotFound)?;
        apply(&mut run)?;
        self.runs.update(tx, &run).await?;
        Ok(())
    }
}
