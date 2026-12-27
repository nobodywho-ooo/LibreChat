use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use chat_application::{GeneratedTurn, RoundEnd, StartedTurn, TurnProgress};
use chat_domain::Title;
use serde::{Deserialize, Serialize};
use shared_domain::Actor;
use temporalio_client::{Client, ClientOptions, ConnectionOptions, Url, WorkflowStartOptions};
use temporalio_macros::{activities, workflow, workflow_methods};
use temporalio_sdk::activities::{ActivityContext, ActivityError};
use temporalio_sdk::{ActivityOptions, Runtime, Worker, WorkerOptions, WorkflowContext, WorkflowResult};

use crate::Runner;

const TASK_QUEUE: &str = "chat-turns";
const HEARTBEAT_EVERY: Duration = Duration::from_secs(10);

#[derive(Debug, thiserror::Error)]
#[error("temporal: {0}")]
pub struct TemporalError(String);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TurnInput {
    pub actor: Actor,
    pub turn: StartedTurn,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoundInput {
    turn: StartedTurn,
    progress: TurnProgress,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoundOutput {
    progress: TurnProgress,
    end: RoundEnd,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompleteInput {
    actor: Actor,
    turn: StartedTurn,
    generated: GeneratedTurn,
}

#[workflow]
#[derive(Default)]
pub struct TurnWorkflow;

#[workflow_methods]
impl TurnWorkflow {
    #[run]
    pub async fn run(ctx: &mut WorkflowContext<Self>, input: TurnInput) -> WorkflowResult<()> {
        let ctx: &WorkflowContext<Self> = ctx;
        let title = ctx.execute_activity(
            TurnActivities::generate_title,
            input.turn.clone(),
            TurnActivities::build_short_options(),
        );
        let reply = async {
            let mut progress = input.turn.start_progress();
            loop {
                let round = RoundInput {
                    turn: input.turn.clone(),
                    progress: progress.clone(),
                };
                match ctx
                    .execute_activity(
                        TurnActivities::run_round,
                        round,
                        TurnActivities::build_round_options(),
                    )
                    .await
                {
                    Ok(out) if out.end == RoundEnd::ToolsRan => progress = out.progress,
                    Ok(out) => return out.progress.into_reply(out.end),
                    Err(_) => return progress.into_reply(RoundEnd::Failed),
                }
            }
        };
        let (title, reply) = futures::join!(title, reply);
        let complete = CompleteInput {
            actor: input.actor,
            turn: input.turn,
            generated: GeneratedTurn::new(reply, title.ok().flatten()),
        };
        ctx.execute_activity(
            TurnActivities::complete,
            complete,
            TurnActivities::build_short_options(),
        )
        .await?;
        Ok(())
    }
}

pub struct TurnActivities {
    runner: Runner,
}

#[activities]
impl TurnActivities {
    #[activity]
    pub async fn run_round(
        self: Arc<Self>,
        ctx: ActivityContext,
        input: RoundInput,
    ) -> Result<RoundOutput, ActivityError> {
        let (progress, end) =
            Self::keep_alive(&ctx, self.runner.run_round(&input.turn, input.progress)).await?;
        Ok(RoundOutput { progress, end })
    }

    #[activity]
    pub async fn generate_title(
        self: Arc<Self>,
        _ctx: ActivityContext,
        turn: StartedTurn,
    ) -> Result<Option<Title>, ActivityError> {
        Ok(self.runner.generate_title(&turn).await)
    }

    #[activity]
    pub async fn complete(
        self: Arc<Self>,
        _ctx: ActivityContext,
        input: CompleteInput,
    ) -> Result<(), ActivityError> {
        self.runner
            .complete(input.actor, &input.turn, input.generated)
            .await;
        Ok(())
    }
}

impl TurnActivities {
    // A round streams for minutes; heartbeats let Temporal retry it soon after this process dies.
    async fn keep_alive<T>(ctx: &ActivityContext, work: impl Future<Output = T>) -> Result<T, ActivityError> {
        tokio::pin!(work);
        let mut ticks = tokio::time::interval(HEARTBEAT_EVERY);
        loop {
            tokio::select! {
                out = &mut work => return Ok(out),
                _ = ticks.tick() => ctx.record_heartbeat(()).await?,
            }
        }
    }

    fn build_round_options() -> ActivityOptions {
        ActivityOptions::with_start_to_close_timeout(Duration::from_secs(60 * 60))
            .heartbeat_timeout(HEARTBEAT_EVERY * 3)
            .build()
    }

    fn build_short_options() -> ActivityOptions {
        ActivityOptions::start_to_close_timeout(Duration::from_secs(120))
    }
}

#[derive(Clone)]
pub struct TurnWorkflows {
    client: Client,
}

impl TurnWorkflows {
    pub async fn connect(address: &str, namespace: &str) -> Result<Self, TemporalError> {
        let target: Url = address.parse().map_err(Self::to_error)?;
        let client = Client::connect(
            ConnectionOptions::new(target).build(),
            ClientOptions::new(namespace).build(),
        )
        .await
        .map_err(Self::to_error)?;
        Ok(Self { client })
    }

    pub fn from_client(client: Client) -> Self {
        Self { client }
    }

    pub async fn start(&self, input: TurnInput) -> Result<(), TemporalError> {
        let id = format!("chat-turn-{}", input.turn.reply_id);
        self.client
            .start_workflow(
                TurnWorkflow::run,
                input,
                WorkflowStartOptions::new(TASK_QUEUE, id).build(),
            )
            .await
            .map_err(Self::to_error)?;
        Ok(())
    }

    pub fn build_worker(&self, runner: Runner) -> Result<TurnWorker, TemporalError> {
        let runtime = Runtime::from_current_tokio(Default::default()).map_err(Self::to_error)?;
        let options = WorkerOptions::new(TASK_QUEUE)
            .register_workflow::<TurnWorkflow>()
            .map_err(Self::to_error)?
            .register_activities(TurnActivities { runner })
            .build();
        let worker = Worker::new(&runtime, self.client.clone(), options).map_err(Self::to_error)?;
        Ok(TurnWorker {
            worker,
            _runtime: runtime,
        })
    }

    fn to_error(err: impl std::fmt::Display) -> TemporalError {
        TemporalError(err.to_string())
    }
}

pub struct TurnWorker {
    worker: Worker,
    _runtime: Runtime,
}

impl TurnWorker {
    pub async fn run(&mut self) -> Result<(), TemporalError> {
        self.worker.run().await.map_err(TurnWorkflows::to_error)
    }
}
