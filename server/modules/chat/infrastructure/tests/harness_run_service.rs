#![allow(clippy::unwrap_used)]

mod common;

use chat_application::{
    AnswerHarnessRunError, CancelHarnessRunError, HarnessRunService, ReportHarnessRunError, StartHarnessRun,
    StartHarnessRunError,
};
use chat_domain::{
    ConversationId, HarnessResult, HarnessRun, HarnessRunError, HarnessRunId, HarnessState, HarnessStatus,
};
use chat_infrastructure::{PgConversationRepository, PgHarnessRunRepository};
use shared_application::Db;
use shared_domain::{Actor, ProjectId};

use common::{FakeModel, build_first_message, build_turn_service, create_project_with, create_user, start};

type Runs = HarnessRunService<PgHarnessRunRepository, PgConversationRepository>;

struct Setup {
    db: Db,
    runs: Runs,
    alice: Actor,
    conversation: ConversationId,
    project: ProjectId,
}

impl Setup {
    async fn new(pool: sqlx::PgPool) -> Self {
        let db = Db::from_pool(pool);
        let alice = create_user(&db).await;
        let project = create_project_with(&db, &[(alice, "member")]).await;
        let turns = build_turn_service(FakeModel::replying(Vec::new()));
        let conversation = start(&db, &turns, alice, build_first_message("Hi"))
            .await
            .conversation_id;
        Self {
            db,
            runs: HarnessRunService::new(PgHarnessRunRepository, PgConversationRepository),
            alice,
            conversation,
            project,
        }
    }

    async fn start_run(&self) -> HarnessRun {
        let mut tx = self.db.write(self.alice).await.unwrap();
        let started = self
            .runs
            .start(
                &mut tx,
                StartHarnessRun {
                    id: HarnessRunId::new(),
                    started_by: self.alice.user_id().unwrap(),
                    conversation_id: self.conversation,
                    project_id: self.project,
                    harness: "hello".into(),
                    inputs: r#"{"name": "Ada"}"#.into(),
                    allowed_tools: vec!["web_search".into()],
                },
            )
            .await
            .unwrap();
        tx.commit(started.run).await.unwrap().into_inner()
    }

    async fn find_status(&self, conversation: ConversationId, run: HarnessRunId) -> Option<HarnessStatus> {
        let mut tx = self.db.read(self.alice).await.unwrap();
        let found = self
            .runs
            .find_in_conversation(&mut tx, conversation, run)
            .await
            .unwrap();
        tx.commit(found.map(|run| run.to_status()))
            .await
            .unwrap()
            .into_inner()
    }

    async fn report<T>(
        &self,
        change: impl AsyncFnOnce(&Runs, &mut shared_application::Tx) -> Result<T, ReportHarnessRunError>,
    ) -> Result<T, ReportHarnessRunError> {
        let mut tx = self.db.write(Actor::System).await.unwrap();
        let result = change(&self.runs, &mut tx).await;
        tx.commit(()).await.unwrap().into_inner();
        result
    }

    async fn answer(
        &self,
        conversation: ConversationId,
        run: HarnessRunId,
        text: &str,
    ) -> Result<(), AnswerHarnessRunError> {
        let mut tx = self.db.write(self.alice).await.unwrap();
        let result = self.runs.answer(&mut tx, conversation, run, text.into()).await;
        tx.commit(()).await.unwrap().into_inner();
        result
    }
}

#[sqlx::test(migrations = "../../../migrations")]
async fn a_started_run_is_running_and_only_found_from_its_conversation(pool: sqlx::PgPool) {
    let setup = Setup::new(pool).await;

    let run = setup.start_run().await;

    assert_eq!(
        setup.find_status(setup.conversation, run.id()).await,
        Some(HarnessStatus {
            state: HarnessState::Running,
            phase: String::new(),
            progress: None,
            question: None,
            error: None,
        })
    );
    assert_eq!(setup.find_status(ConversationId::new(), run.id()).await, None);
    assert_eq!(run.parts().started_by, setup.alice.user_id().unwrap());
}

#[sqlx::test(migrations = "../../../migrations")]
async fn a_user_cannot_start_a_run_on_someone_elses_behalf_but_the_system_can(pool: sqlx::PgPool) {
    let setup = Setup::new(pool).await;
    let bob = create_user(&setup.db).await;
    let input = || StartHarnessRun {
        id: HarnessRunId::new(),
        started_by: setup.alice.user_id().unwrap(),
        conversation_id: setup.conversation,
        project_id: setup.project,
        harness: "hello".into(),
        inputs: "{}".into(),
        allowed_tools: vec!["web_search".into()],
    };

    let mut tx = setup.db.write(bob).await.unwrap();
    let by_bob = setup.runs.start(&mut tx, input()).await;
    drop(tx);
    let mut tx = setup.db.write(Actor::System).await.unwrap();
    let by_system = setup.runs.start(&mut tx, input()).await.unwrap();
    let token = by_system.token.0.clone();
    let wrong = "0".repeat(64);
    let checks = (
        setup
            .runs
            .verify_token(&mut tx, by_system.run.id(), &token)
            .await
            .unwrap(),
        setup
            .runs
            .verify_token(&mut tx, by_system.run.id(), &wrong)
            .await
            .unwrap(),
        setup
            .runs
            .verify_token(&mut tx, by_system.run.id(), "not hex")
            .await
            .unwrap(),
        setup
            .runs
            .verify_token(&mut tx, HarnessRunId::new(), &token)
            .await
            .unwrap(),
    );
    tx.commit(()).await.unwrap().into_inner();

    assert!(matches!(by_bob, Err(StartHarnessRunError::Forbidden)));
    assert_eq!(by_system.run.parts().started_by, setup.alice.user_id().unwrap());
    assert_eq!(token.len(), 64);
    assert_eq!(checks, (true, false, false, false));
}

#[sqlx::test(migrations = "../../../migrations")]
async fn a_question_is_answered_from_the_conversation_and_the_answer_is_taken_once(pool: sqlx::PgPool) {
    let setup = Setup::new(pool).await;
    let id = setup.start_run().await.id();
    setup
        .report(async |runs, tx| {
            runs.record_progress(tx, id, "greeting".into(), Some(40), None)
                .await
        })
        .await
        .unwrap();
    setup
        .report(async |runs, tx| runs.ask(tx, id, "What should I say?".into()).await)
        .await
        .unwrap();

    let waiting = setup.find_status(setup.conversation, id).await.unwrap();
    assert_eq!(waiting.state, HarnessState::WaitingForAnswer);
    assert_eq!(waiting.question.as_deref(), Some("What should I say?"));
    assert_eq!(waiting.phase, "greeting");
    assert_eq!(waiting.progress, Some(40));
    assert!(matches!(
        setup.answer(ConversationId::new(), id, "Hi").await,
        Err(AnswerHarnessRunError::NotFound)
    ));
    assert_eq!(
        setup
            .report(async |runs, tx| runs.take_answer(tx, id).await)
            .await
            .unwrap(),
        None
    );

    setup
        .answer(setup.conversation, id, "Hello, world")
        .await
        .unwrap();

    assert_eq!(
        setup.find_status(setup.conversation, id).await.unwrap().state,
        HarnessState::Running
    );
    assert_eq!(
        setup
            .report(async |runs, tx| runs.take_answer(tx, id).await)
            .await
            .unwrap()
            .as_deref(),
        Some("Hello, world")
    );
    assert_eq!(
        setup
            .report(async |runs, tx| runs.take_answer(tx, id).await)
            .await
            .unwrap(),
        None
    );
    assert!(matches!(
        setup.answer(setup.conversation, id, "Again").await,
        Err(AnswerHarnessRunError::Rejected(HarnessRunError::NotWaiting))
    ));
}

#[sqlx::test(migrations = "../../../migrations")]
async fn a_finished_run_keeps_its_result_and_accepts_no_more_reports(pool: sqlx::PgPool) {
    let setup = Setup::new(pool).await;
    let id = setup.start_run().await.id();
    let result = HarnessResult {
        summary: "Ada answered.".into(),
        outputs: vec!["/workspace/outputs/hello.txt".into()],
        open_questions: vec!["Anything else?".into()],
    };

    setup
        .report(async |runs, tx| runs.finish(tx, id, result.clone()).await)
        .await
        .unwrap();

    let mut tx = setup.db.read(setup.alice).await.unwrap();
    let run = setup
        .runs
        .find_in_conversation(&mut tx, setup.conversation, id)
        .await
        .unwrap()
        .unwrap();
    drop(tx);
    assert_eq!(run.to_status().state, HarnessState::Done);
    assert_eq!(run.result(), Some(&result));
    assert!(matches!(
        setup
            .report(async |runs, tx| runs.fail(tx, id, "late".into()).await)
            .await,
        Err(ReportHarnessRunError::Rejected(HarnessRunError::Ended))
    ));
    assert!(matches!(
        setup
            .report(async |runs, tx| runs.ask(tx, HarnessRunId::new(), "?".into()).await)
            .await,
        Err(ReportHarnessRunError::NotFound)
    ));
}

#[sqlx::test(migrations = "../../../migrations")]
async fn a_run_is_cancelled_from_its_conversation_and_its_token_stops_working(pool: sqlx::PgPool) {
    let setup = Setup::new(pool).await;
    let mut tx = setup.db.write(Actor::System).await.unwrap();
    let started = setup
        .runs
        .start(
            &mut tx,
            StartHarnessRun {
                id: HarnessRunId::new(),
                started_by: setup.alice.user_id().unwrap(),
                conversation_id: setup.conversation,
                project_id: setup.project,
                harness: "hello".into(),
                inputs: "{}".into(),
                allowed_tools: Vec::new(),
            },
        )
        .await
        .unwrap();
    let id = started.run.id();
    let token = started.token.0.clone();
    let elsewhere = setup.runs.cancel(&mut tx, ConversationId::new(), id).await;
    assert!(setup.runs.verify_token(&mut tx, id, &token).await.unwrap());
    let cancelled = setup.runs.cancel(&mut tx, setup.conversation, id).await.unwrap();
    let again = setup.runs.cancel(&mut tx, setup.conversation, id).await;
    let token_works = setup.runs.verify_token(&mut tx, id, &token).await.unwrap();
    tx.commit(()).await.unwrap().into_inner();

    assert!(matches!(elsewhere, Err(CancelHarnessRunError::NotFound)));
    assert_eq!(cancelled.to_status().state, HarnessState::Cancelled);
    assert!(matches!(
        again,
        Err(CancelHarnessRunError::Rejected(HarnessRunError::Ended))
    ));
    assert!(!token_works);
}

#[sqlx::test(migrations = "../../../migrations")]
async fn a_waiting_run_can_fail_with_its_error(pool: sqlx::PgPool) {
    let setup = Setup::new(pool).await;
    let id = setup.start_run().await.id();
    setup
        .report(async |runs, tx| runs.ask(tx, id, "Confirm?".into()).await)
        .await
        .unwrap();

    setup
        .report(async |runs, tx| runs.fail(tx, id, "the process exited".into()).await)
        .await
        .unwrap();

    let failed = setup.find_status(setup.conversation, id).await.unwrap();
    assert_eq!(failed.state, HarnessState::Failed);
    assert_eq!(failed.question, None);
    assert_eq!(failed.error.as_deref(), Some("the process exited"));
}

#[sqlx::test(migrations = "../../../migrations")]
async fn a_project_lists_each_harness_with_its_latest_run_for_its_members_only(pool: sqlx::PgPool) {
    let setup = Setup::new(pool).await;
    let first = setup.start_run().await;
    let mut tx = setup.db.write(Actor::System).await.unwrap();
    setup
        .runs
        .fail(&mut tx, first.id(), "crashed".into())
        .await
        .unwrap();
    tx.commit(()).await.unwrap().into_inner();
    setup.start_run().await;
    let stranger = create_user(&setup.db).await;

    let mut tx = setup.db.read(setup.alice).await.unwrap();
    let latest = setup
        .runs
        .list_latest_in_project(&mut tx, setup.project)
        .await
        .unwrap();
    tx.commit(()).await.unwrap().into_inner();
    let mut tx = setup.db.read(stranger).await.unwrap();
    let hidden = setup
        .runs
        .list_latest_in_project(&mut tx, setup.project)
        .await
        .unwrap();
    tx.commit(()).await.unwrap().into_inner();

    let latest = latest.unwrap();
    assert_eq!(latest.len(), 1);
    assert_eq!(
        (latest[0].harness.as_str(), latest[0].state),
        ("hello", HarnessState::Running)
    );
    assert!(hidden.is_none());
}
