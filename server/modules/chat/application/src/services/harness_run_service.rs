use chat_domain::{
    Conversation, ConversationId, ConversationPolicy, HarnessCall, HarnessMessage, HarnessResult, HarnessRun,
    HarnessRunError, HarnessRunId, ProgressOutcome, ProjectAccess,
};
use chrono::{DateTime, Utc};
use shared_application::{DbError, Tx};
use shared_domain::{Actor, ProjectId, UserId};

use crate::{
    ConversationRepository, HarnessRunRepository, HarnessRunToken, HarnessRunView, LatestHarnessRun,
};

#[derive(Debug, Clone, Default)]
pub struct HarnessWatchers {
    pub conversation: Option<ConversationId>,
    pub users: Vec<UserId>,
}

#[derive(Clone)]
pub struct HarnessRunService<R: HarnessRunRepository, C: ConversationRepository> {
    runs: R,
    conversations: C,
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
pub enum CancelHarnessRunError {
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

impl<R: HarnessRunRepository, C: ConversationRepository> HarnessRunService<R, C> {
    pub fn new(runs: R, conversations: C) -> Self {
        Self { runs, conversations }
    }

    pub async fn list_watchers(&self, tx: &mut Tx, id: HarnessRunId) -> Result<HarnessWatchers, DbError> {
        let Some(run) = self.runs.find(tx, id).await? else {
            return Ok(HarnessWatchers::default());
        };
        let users = match self.conversations.find(tx, run.conversation_id()).await? {
            Some(conversation) => conversation.participants().collect(),
            None => Vec::new(),
        };
        Ok(HarnessWatchers {
            conversation: Some(run.conversation_id()),
            users,
        })
    }

    pub async fn list_latest_in_project(
        &self,
        tx: &mut Tx,
        project: ProjectId,
    ) -> Result<Option<Vec<LatestHarnessRun>>, DbError> {
        let Some(user) = tx.actor().user_id() else {
            return Ok(None);
        };
        if self.conversations.find_project_access(tx, project, user).await? == ProjectAccess::None {
            return Ok(None);
        }
        Ok(Some(self.runs.list_latest_by_project(tx, project).await?))
    }

    pub async fn list_for_reader(
        &self,
        tx: &mut Tx,
        conversation_id: ConversationId,
    ) -> Result<Option<Vec<HarnessRunView>>, DbError> {
        if !self
            .check_conversation(tx, conversation_id, ConversationPolicy::can_read)
            .await?
        {
            return Ok(None);
        }
        Ok(Some(
            self.runs.list_views_by_conversation(tx, conversation_id).await?,
        ))
    }

    pub async fn answer_for_participant(
        &self,
        tx: &mut Tx,
        conversation_id: ConversationId,
        id: HarnessRunId,
        text: String,
    ) -> Result<(), AnswerHarnessRunError> {
        if !self
            .check_conversation(tx, conversation_id, ConversationPolicy::can_post)
            .await?
        {
            return Err(AnswerHarnessRunError::NotFound);
        }
        self.answer(tx, conversation_id, id, text).await
    }

    pub async fn cancel_for_participant(
        &self,
        tx: &mut Tx,
        conversation_id: ConversationId,
        id: HarnessRunId,
    ) -> Result<HarnessRun, CancelHarnessRunError> {
        if !self
            .check_conversation(tx, conversation_id, ConversationPolicy::can_post)
            .await?
        {
            return Err(CancelHarnessRunError::NotFound);
        }
        self.cancel(tx, conversation_id, id).await
    }

    async fn check_conversation(
        &self,
        tx: &mut Tx,
        conversation_id: ConversationId,
        policy: fn(&Actor, &Conversation, ProjectAccess) -> bool,
    ) -> Result<bool, DbError> {
        let Some(user) = tx.actor().user_id() else {
            return Ok(false);
        };
        let access = self
            .conversations
            .find_access_through_project(tx, conversation_id, user)
            .await?;
        let conversation = self.conversations.find(tx, conversation_id).await?;
        Ok(conversation.is_some_and(|conversation| policy(tx.actor(), &conversation, access)))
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
        let message = run.answer(text, tx.actor().user_id())?;
        self.runs.update(tx, &run).await?;
        self.runs.insert_message(tx, id, &message).await?;
        Ok(())
    }

    pub async fn cancel(
        &self,
        tx: &mut Tx,
        conversation_id: ConversationId,
        id: HarnessRunId,
    ) -> Result<HarnessRun, CancelHarnessRunError> {
        let mut run = self
            .runs
            .find_for_update(tx, id)
            .await?
            .filter(|run| run.conversation_id() == conversation_id)
            .ok_or(CancelHarnessRunError::NotFound)?;
        let message = run.cancel(tx.actor().user_id())?;
        self.runs.update(tx, &run).await?;
        self.runs.insert_message(tx, id, &message).await?;
        Ok(run)
    }

    pub async fn list_active(
        &self,
        tx: &mut Tx,
        started_before: DateTime<Utc>,
    ) -> Result<Vec<HarnessRun>, DbError> {
        self.runs.list_active(tx, started_before).await
    }

    pub async fn record_progress(
        &self,
        tx: &mut Tx,
        id: HarnessRunId,
        phase: String,
        progress: Option<u8>,
        detail: Option<String>,
    ) -> Result<(), ReportHarnessRunError> {
        let mut run = self
            .runs
            .find_for_update(tx, id)
            .await?
            .ok_or(ReportHarnessRunError::NotFound)?;
        let outcome = run.record_progress(phase, progress, detail)?;
        self.runs.update(tx, &run).await?;
        match outcome {
            ProgressOutcome::NewStep(step) => self.runs.insert_message(tx, id, &step).await?,
            ProgressOutcome::StepDetail(detail) => self.runs.update_last_step_detail(tx, id, &detail).await?,
            ProgressOutcome::Unchanged => {}
        }
        Ok(())
    }

    pub async fn ask(
        &self,
        tx: &mut Tx,
        id: HarnessRunId,
        question: String,
    ) -> Result<(), ReportHarnessRunError> {
        self.change(tx, id, |run| run.ask(question).map(Some)).await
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
        self.change(tx, id, |run| run.finish(result).map(Some)).await
    }

    pub async fn fail(
        &self,
        tx: &mut Tx,
        id: HarnessRunId,
        error: String,
    ) -> Result<(), ReportHarnessRunError> {
        self.change(tx, id, |run| run.fail(error).map(Some)).await
    }

    async fn change(
        &self,
        tx: &mut Tx,
        id: HarnessRunId,
        apply: impl FnOnce(&mut HarnessRun) -> Result<Option<HarnessMessage>, HarnessRunError>,
    ) -> Result<(), ReportHarnessRunError> {
        let mut run = self
            .runs
            .find_for_update(tx, id)
            .await?
            .ok_or(ReportHarnessRunError::NotFound)?;
        let message = apply(&mut run)?;
        self.runs.update(tx, &run).await?;
        if let Some(message) = message {
            self.runs.insert_message(tx, id, &message).await?;
        }
        Ok(())
    }
}
