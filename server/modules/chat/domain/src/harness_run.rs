use shared_domain::{ProjectId, UserId};
use uuid::Uuid;

use crate::{ConversationId, HarnessResult, HarnessRunId, HarnessState, HarnessStatus};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HarnessRunError {
    #[error("the run has ended")]
    Ended,
    #[error("the run is waiting for an answer")]
    Waiting,
    #[error("the run is not waiting for an answer")]
    NotWaiting,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HarnessCallKind {
    Llm,
    Tool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HarnessCall {
    pub id: Uuid,
    pub run: HarnessRunId,
    pub kind: HarnessCallKind,
    pub name: String,
    pub input: String,
    pub outcome: Result<String, String>,
}

impl HarnessCall {
    pub fn new(
        run: HarnessRunId,
        kind: HarnessCallKind,
        name: String,
        input: String,
        outcome: Result<String, String>,
    ) -> Self {
        Self {
            id: Uuid::now_v7(),
            run,
            kind,
            name,
            input,
            outcome,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HarnessRunParts {
    pub id: HarnessRunId,
    pub conversation_id: ConversationId,
    pub project_id: ProjectId,
    pub started_by: UserId,
    pub harness: String,
    pub inputs: String,
    pub allowed_tools: Vec<String>,
    pub status: HarnessState,
    pub phase: String,
    pub progress: Option<u8>,
    pub question: Option<String>,
    pub answer: Option<String>,
    pub result: Option<HarnessResult>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HarnessRun {
    parts: HarnessRunParts,
}

impl HarnessRun {
    pub fn start(
        id: HarnessRunId,
        conversation_id: ConversationId,
        project_id: ProjectId,
        started_by: UserId,
        harness: String,
        inputs: String,
        allowed_tools: Vec<String>,
    ) -> Self {
        Self {
            parts: HarnessRunParts {
                id,
                conversation_id,
                project_id,
                started_by,
                harness,
                inputs,
                allowed_tools,
                status: HarnessState::Running,
                phase: String::new(),
                progress: None,
                question: None,
                answer: None,
                result: None,
                error: None,
            },
        }
    }

    pub fn restore(parts: HarnessRunParts) -> Self {
        Self { parts }
    }

    pub fn parts(&self) -> &HarnessRunParts {
        &self.parts
    }

    pub fn id(&self) -> HarnessRunId {
        self.parts.id
    }

    pub fn conversation_id(&self) -> ConversationId {
        self.parts.conversation_id
    }

    pub fn harness(&self) -> &str {
        &self.parts.harness
    }

    pub fn inputs(&self) -> &str {
        &self.parts.inputs
    }

    pub fn project_id(&self) -> ProjectId {
        self.parts.project_id
    }

    pub fn started_by(&self) -> UserId {
        self.parts.started_by
    }

    pub fn allows_tool(&self, name: &str) -> bool {
        self.parts.allowed_tools.iter().any(|tool| tool == name)
    }

    pub fn result(&self) -> Option<&HarnessResult> {
        self.parts.result.as_ref()
    }

    pub fn to_status(&self) -> HarnessStatus {
        HarnessStatus {
            state: self.parts.status,
            phase: self.parts.phase.clone(),
            progress: self.parts.progress,
            question: self.parts.question.clone(),
            error: self.parts.error.clone(),
        }
    }

    pub fn record_progress(&mut self, phase: String, progress: Option<u8>) -> Result<(), HarnessRunError> {
        self.check_running()?;
        self.parts.phase = phase;
        self.parts.progress = progress.map(|progress| progress.min(100));
        Ok(())
    }

    pub fn ask(&mut self, question: String) -> Result<(), HarnessRunError> {
        self.check_running()?;
        self.parts.status = HarnessState::WaitingForAnswer;
        self.parts.question = Some(question);
        self.parts.answer = None;
        Ok(())
    }

    pub fn answer(&mut self, text: String) -> Result<(), HarnessRunError> {
        if self.is_ended() {
            return Err(HarnessRunError::Ended);
        }
        if self.parts.status != HarnessState::WaitingForAnswer {
            return Err(HarnessRunError::NotWaiting);
        }
        self.parts.status = HarnessState::Running;
        self.parts.question = None;
        self.parts.answer = Some(text);
        Ok(())
    }

    pub fn take_answer(&mut self) -> Option<String> {
        self.parts.answer.take()
    }

    pub fn finish(&mut self, result: HarnessResult) -> Result<(), HarnessRunError> {
        self.check_running()?;
        self.parts.status = HarnessState::Done;
        self.parts.result = Some(result);
        Ok(())
    }

    pub fn fail(&mut self, error: String) -> Result<(), HarnessRunError> {
        if self.is_ended() {
            return Err(HarnessRunError::Ended);
        }
        self.parts.status = HarnessState::Failed;
        self.parts.question = None;
        self.parts.error = Some(error);
        Ok(())
    }

    fn check_running(&self) -> Result<(), HarnessRunError> {
        match self.parts.status {
            HarnessState::Running => Ok(()),
            HarnessState::WaitingForAnswer => Err(HarnessRunError::Waiting),
            HarnessState::Done | HarnessState::Failed => Err(HarnessRunError::Ended),
        }
    }

    fn is_ended(&self) -> bool {
        matches!(self.parts.status, HarnessState::Done | HarnessState::Failed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn start_run() -> HarnessRun {
        HarnessRun::start(
            HarnessRunId::new(),
            ConversationId::new(),
            ProjectId::new(),
            UserId::new(),
            "hello".into(),
            "{}".into(),
            vec!["web_search".into()],
        )
    }

    fn build_result() -> HarnessResult {
        HarnessResult {
            summary: "Done.".into(),
            outputs: Vec::new(),
            open_questions: Vec::new(),
        }
    }

    #[test]
    fn a_question_waits_for_one_answer_that_is_taken_once() {
        let mut run = start_run();
        run.ask("Confirm?".into()).unwrap();
        assert_eq!(run.to_status().state, HarnessState::WaitingForAnswer);
        assert_eq!(
            run.record_progress("x".into(), None),
            Err(HarnessRunError::Waiting)
        );

        run.answer("Yes".into()).unwrap();

        assert_eq!(run.to_status().state, HarnessState::Running);
        assert_eq!(run.to_status().question, None);
        assert_eq!(run.take_answer().as_deref(), Some("Yes"));
        assert_eq!(run.take_answer(), None);
        assert_eq!(run.answer("Again".into()), Err(HarnessRunError::NotWaiting));
    }

    #[test]
    fn an_ended_run_accepts_nothing_and_stays_unchanged() {
        let mut run = start_run();
        run.finish(build_result()).unwrap();
        let done = run.clone();

        assert_eq!(run.fail("late".into()), Err(HarnessRunError::Ended));
        assert_eq!(run.ask("?".into()), Err(HarnessRunError::Ended));
        assert_eq!(run.answer("!".into()), Err(HarnessRunError::Ended));
        assert_eq!(run, done);
    }

    #[test]
    fn a_waiting_run_can_fail_and_drops_its_question() {
        let mut run = start_run();
        run.ask("Confirm?".into()).unwrap();

        run.fail("the sandbox stopped".into()).unwrap();

        let status = run.to_status();
        assert_eq!(status.state, HarnessState::Failed);
        assert_eq!(status.question, None);
        assert_eq!(status.error.as_deref(), Some("the sandbox stopped"));
    }

    #[test]
    fn a_run_allows_only_the_tools_it_started_with() {
        let run = start_run();
        assert!(run.allows_tool("web_search"));
        assert!(!run.allows_tool("run_bash"));
    }

    #[test]
    fn progress_is_capped_at_a_hundred() {
        let mut run = start_run();
        run.record_progress("files".into(), Some(250)).unwrap();
        assert_eq!(run.to_status().progress, Some(100));
    }
}
