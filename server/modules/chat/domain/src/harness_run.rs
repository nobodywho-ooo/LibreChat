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
pub enum HarnessMessageKind {
    Step,
    Question,
    Answer,
    Finished,
    Failed,
    Cancelled,
}

// One entry of a run's thread in its conversation, produced by each change of the run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HarnessMessage {
    pub kind: HarnessMessageKind,
    pub text: String,
    pub author: Option<UserId>,
    pub detail: Option<String>,
}

impl HarnessMessage {
    fn from_harness(kind: HarnessMessageKind, text: String) -> Self {
        Self {
            kind,
            text,
            author: None,
            detail: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProgressOutcome {
    NewStep(HarnessMessage),
    StepDetail(String),
    Unchanged,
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

    pub fn record_progress(
        &mut self,
        phase: String,
        progress: Option<u8>,
        detail: Option<String>,
    ) -> Result<ProgressOutcome, HarnessRunError> {
        self.check_running()?;
        let outcome = if !phase.is_empty() && phase != self.parts.phase {
            ProgressOutcome::NewStep(HarnessMessage {
                detail,
                ..HarnessMessage::from_harness(HarnessMessageKind::Step, phase.clone())
            })
        } else {
            match detail {
                Some(detail) if !phase.is_empty() => ProgressOutcome::StepDetail(detail),
                _ => ProgressOutcome::Unchanged,
            }
        };
        self.parts.phase = phase;
        self.parts.progress = progress.map(|progress| progress.min(100));
        Ok(outcome)
    }

    pub fn ask(&mut self, question: String) -> Result<HarnessMessage, HarnessRunError> {
        self.check_running()?;
        self.parts.status = HarnessState::WaitingForAnswer;
        self.parts.question = Some(question.clone());
        self.parts.answer = None;
        Ok(HarnessMessage::from_harness(
            HarnessMessageKind::Question,
            question,
        ))
    }

    pub fn answer(
        &mut self,
        text: String,
        author: Option<UserId>,
    ) -> Result<HarnessMessage, HarnessRunError> {
        if self.is_ended() {
            return Err(HarnessRunError::Ended);
        }
        if self.parts.status != HarnessState::WaitingForAnswer {
            return Err(HarnessRunError::NotWaiting);
        }
        self.parts.status = HarnessState::Running;
        self.parts.question = None;
        self.parts.answer = Some(text.clone());
        Ok(HarnessMessage {
            kind: HarnessMessageKind::Answer,
            text,
            author,
            detail: None,
        })
    }

    pub fn take_answer(&mut self) -> Option<String> {
        self.parts.answer.take()
    }

    pub fn finish(&mut self, result: HarnessResult) -> Result<HarnessMessage, HarnessRunError> {
        self.check_running()?;
        let summary = result.summary.clone();
        self.parts.status = HarnessState::Done;
        self.parts.result = Some(result);
        Ok(HarnessMessage::from_harness(
            HarnessMessageKind::Finished,
            summary,
        ))
    }

    pub fn fail(&mut self, error: String) -> Result<HarnessMessage, HarnessRunError> {
        if self.is_ended() {
            return Err(HarnessRunError::Ended);
        }
        self.parts.status = HarnessState::Failed;
        self.parts.question = None;
        self.parts.error = Some(error.clone());
        Ok(HarnessMessage::from_harness(HarnessMessageKind::Failed, error))
    }

    pub fn cancel(&mut self, by: Option<UserId>) -> Result<HarnessMessage, HarnessRunError> {
        if self.is_ended() {
            return Err(HarnessRunError::Ended);
        }
        self.parts.status = HarnessState::Cancelled;
        self.parts.question = None;
        self.parts.answer = None;
        Ok(HarnessMessage {
            kind: HarnessMessageKind::Cancelled,
            text: String::new(),
            author: by,
            detail: None,
        })
    }

    fn check_running(&self) -> Result<(), HarnessRunError> {
        match self.parts.status {
            HarnessState::Running => Ok(()),
            HarnessState::WaitingForAnswer => Err(HarnessRunError::Waiting),
            HarnessState::Done | HarnessState::Failed | HarnessState::Cancelled => {
                Err(HarnessRunError::Ended)
            }
        }
    }

    fn is_ended(&self) -> bool {
        matches!(
            self.parts.status,
            HarnessState::Done | HarnessState::Failed | HarnessState::Cancelled
        )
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
            run.record_progress("x".into(), None, None),
            Err(HarnessRunError::Waiting)
        );

        run.answer("Yes".into(), None).unwrap();

        assert_eq!(run.to_status().state, HarnessState::Running);
        assert_eq!(run.to_status().question, None);
        assert_eq!(run.take_answer().as_deref(), Some("Yes"));
        assert_eq!(run.take_answer(), None);
        assert_eq!(run.answer("Again".into(), None), Err(HarnessRunError::NotWaiting));
    }

    #[test]
    fn an_ended_run_accepts_nothing_and_stays_unchanged() {
        let mut run = start_run();
        run.finish(build_result()).unwrap();
        let done = run.clone();

        assert_eq!(run.fail("late".into()), Err(HarnessRunError::Ended));
        assert_eq!(run.ask("?".into()), Err(HarnessRunError::Ended));
        assert_eq!(run.answer("!".into(), None), Err(HarnessRunError::Ended));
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
    fn a_cancelled_run_drops_its_question_and_accepts_nothing_more() {
        let mut run = start_run();
        run.ask("Confirm?".into()).unwrap();

        run.cancel(None).unwrap();

        assert_eq!(run.to_status().state, HarnessState::Cancelled);
        assert_eq!(run.to_status().question, None);
        assert_eq!(run.cancel(None), Err(HarnessRunError::Ended));
        assert_eq!(run.answer("late".into(), None), Err(HarnessRunError::Ended));
        assert_eq!(
            run.record_progress("x".into(), None, None),
            Err(HarnessRunError::Ended)
        );
    }

    #[test]
    fn progress_is_capped_at_a_hundred() {
        let mut run = start_run();
        run.record_progress("files".into(), Some(250), None).unwrap();
        assert_eq!(run.to_status().progress, Some(100));
    }

    #[test]
    fn each_change_adds_to_the_thread_and_a_repeated_phase_does_not() {
        let mut run = start_run();
        let someone = UserId::new();

        let step = run.record_progress("reading".into(), Some(10), None).unwrap();
        let same = run.record_progress("reading".into(), Some(40), None).unwrap();
        let found = run
            .record_progress("reading".into(), Some(50), Some("12 pages".into()))
            .unwrap();
        let question = run.ask("Which one?".into()).unwrap();
        let answer = run.answer("The first".into(), Some(someone)).unwrap();
        let finished = run.finish(build_result()).unwrap();

        let ProgressOutcome::NewStep(step) = step else {
            panic!("a new phase is a new step");
        };
        assert_eq!(
            (step.kind, step.text),
            (HarnessMessageKind::Step, "reading".into())
        );
        assert_eq!(same, ProgressOutcome::Unchanged);
        assert_eq!(found, ProgressOutcome::StepDetail("12 pages".into()));
        assert_eq!(
            (question.kind, question.text),
            (HarnessMessageKind::Question, "Which one?".into())
        );
        assert_eq!(
            (answer.kind, answer.author),
            (HarnessMessageKind::Answer, Some(someone))
        );
        assert_eq!(
            (finished.kind, finished.text),
            (HarnessMessageKind::Finished, "Done.".into())
        );
    }
}
