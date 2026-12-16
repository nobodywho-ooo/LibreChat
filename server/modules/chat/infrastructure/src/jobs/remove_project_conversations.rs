use shared_application::Db;
use shared_domain::{Actor, ProjectId};
use shared_infrastructure::RemoveProjectConversationsJob;
use sqlx::{Postgres, Transaction};
use underway::Task;
use underway::task::{Error as TaskError, Result as TaskResult};

use crate::Conversations;

pub struct RemoveProjectConversationsTask {
    db: Db,
    conversations: Conversations,
}

impl RemoveProjectConversationsTask {
    pub fn new(db: Db, conversations: Conversations) -> Self {
        Self { db, conversations }
    }

    fn to_retryable(err: impl std::fmt::Display) -> TaskError {
        TaskError::Retryable(err.to_string())
    }
}

impl Task for RemoveProjectConversationsTask {
    type Input = RemoveProjectConversationsJob;
    type Output = ();

    async fn execute(
        &self,
        _tx: Transaction<'_, Postgres>,
        job: RemoveProjectConversationsJob,
    ) -> TaskResult<()> {
        let mut tx = self.db.write(Actor::System).await.map_err(Self::to_retryable)?;
        // Generations still running in the API for a removed conversation are not
        // cancelled from here; they fail when they store their reply.
        self.conversations
            .remove_by_project(&mut tx, ProjectId(job.project_id), job.action.into())
            .await
            .map_err(Self::to_retryable)?;
        tx.commit(()).await.map_err(Self::to_retryable)?.into_inner();
        Ok(())
    }
}
