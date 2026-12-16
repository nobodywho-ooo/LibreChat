use std::future::Future;
use std::sync::Arc;

use anyhow::Context;
use serde::Serialize;
use serde::de::DeserializeOwned;
use shared_application::{Db, DbError, Tx};
use shared_domain::ConversationsOnProjectDelete;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use underway::{Queue, Task, Worker};
use uuid::Uuid;

pub trait JobPayload: Serialize + DeserializeOwned + Send + 'static {
    const QUEUE: &'static str;
}

pub struct JobQueue;

impl JobQueue {
    pub async fn enqueue<P: JobPayload>(tx: &mut Tx, payload: &P) -> Result<(), DbError> {
        let input =
            serde_json::to_value(payload).map_err(|err| DbError::from(sqlx::Error::Encode(err.into())))?;
        // Not through underway's `Queue`, which needs a pool to build. The columns left out
        // get the defaults underway writes for a task that keeps the default timeout,
        // retry policy and priority, as every task here does.
        sqlx::query!(
            "INSERT INTO underway.task (id, task_queue_name, input) VALUES ($1, $2, $3)",
            Uuid::now_v7(),
            P::QUEUE,
            input,
        )
        .execute(tx.conn())
        .await?;
        Ok(())
    }
}

pub struct JobWorkers {
    db: Db,
    shutdown: CancellationToken,
    running: JoinSet<Result<(), underway::worker::Error>>,
}

impl JobWorkers {
    pub fn new(db: &Db) -> Self {
        Self {
            db: db.clone(),
            shutdown: CancellationToken::new(),
            running: JoinSet::new(),
        }
    }

    pub fn spawn<T>(&mut self, task: T)
    where
        T: Task + Sync,
        T::Input: JobPayload,
    {
        let pool = self.db.pool().clone();
        let shutdown = self.shutdown.clone();
        self.running.spawn(async move {
            let queue = Queue::builder().name(T::Input::QUEUE).pool(pool).build().await?;
            let mut worker = Worker::new(Arc::new(queue), task);
            worker.set_shutdown_token(shutdown);
            worker.run().await
        });
    }

    pub async fn run_until(mut self, stop: impl Future<Output = ()>) -> anyhow::Result<()> {
        let failed = tokio::select! {
            () = stop => None,
            Some(stopped) = self.running.join_next() => Some(stopped),
        };
        self.shutdown.cancel();
        if let Some(stopped) = failed {
            stopped?.context("a job worker stopped")?;
        }
        while let Some(stopped) = self.running.join_next().await {
            stopped?.context("a job worker failed")?;
        }
        Ok(())
    }
}

// The jobs one module enqueues for another to run. Only their payloads are shared;
// each module keeps the handler for the jobs it receives.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectConversationsAction {
    Delete,
    Archive,
}

impl From<ConversationsOnProjectDelete> for ProjectConversationsAction {
    fn from(choice: ConversationsOnProjectDelete) -> Self {
        match choice {
            ConversationsOnProjectDelete::Delete => Self::Delete,
            ConversationsOnProjectDelete::Archive => Self::Archive,
        }
    }
}

impl From<ProjectConversationsAction> for ConversationsOnProjectDelete {
    fn from(action: ProjectConversationsAction) -> Self {
        match action {
            ProjectConversationsAction::Delete => Self::Delete,
            ProjectConversationsAction::Archive => Self::Archive,
        }
    }
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct RemoveProjectConversationsJob {
    pub project_id: Uuid,
    pub action: ProjectConversationsAction,
    pub on_behalf_of: Option<Uuid>,
}

impl JobPayload for RemoveProjectConversationsJob {
    const QUEUE: &'static str = "chat_remove_project_conversations";
}
