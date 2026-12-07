use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use chat_application::{
    CompleteTurnError, ConversationRepository, LanguageModel, MessageRepository, StartedTurn, TurnService,
};
use shared_application::{Db, DbError};
use shared_domain::Actor;

use crate::frames::Frame;
use crate::generations::{Generation, Generations};
use crate::user_events::{UserEvent, UserEvents};

const KEEP_FINISHED: Duration = Duration::from_secs(60);

#[derive(Debug, thiserror::Error)]
enum CompletionFailed {
    #[error(transparent)]
    Database(#[from] DbError),
    #[error(transparent)]
    Turn(#[from] CompleteTurnError),
}

#[derive(Clone)]
pub struct TurnRunner<C, M, L>
where
    C: ConversationRepository,
    M: MessageRepository,
    L: LanguageModel,
{
    db: Db,
    turns: TurnService<C, M, L>,
    generations: Generations,
    events: UserEvents,
}

impl<C, M, L> TurnRunner<C, M, L>
where
    C: ConversationRepository,
    M: MessageRepository,
    L: LanguageModel,
{
    pub fn new(db: Db, turns: TurnService<C, M, L>, generations: Generations, events: UserEvents) -> Self {
        Self {
            db,
            turns,
            generations,
            events,
        }
    }

    pub async fn run(&self, actor: Actor, generation: Arc<Generation>, turn: StartedTurn) {
        generation.push(Frame::encode_created(&turn.user_message));

        let mut opened = BTreeSet::new();
        let generated = self
            .turns
            .generate(
                &turn,
                |part, delta| {
                    if opened.insert(part) {
                        generation.push(Frame::encode_run_step(turn.reply_id, part));
                    }
                    generation.push(Frame::encode_delta(turn.reply_id, part, delta));
                },
                generation.wait_for_cancel(),
            )
            .await;

        let completed: Result<_, CompletionFailed> = async {
            let mut tx = self.db.write(actor).await?;
            let completed = self.turns.complete(&mut tx, generated).await?;
            Ok(tx.commit(completed).await?.into_inner())
        }
        .await;

        match completed {
            Ok(completed) => {
                if let Some(title) = &completed.new_title {
                    generation.push(Frame::encode_title(turn.conversation_id, title));
                    self.events.publish(
                        turn.participants.iter().copied(),
                        &UserEvent::TitleSet {
                            conversation_id: turn.conversation_id.0,
                            title: title.as_str().to_owned(),
                        },
                    );
                }
                generation.push(Frame::encode_final(&turn.user_message, &completed));
            }
            Err(err) => {
                tracing::error!(error = %err, conversation = %turn.conversation_id, "storing the reply failed");
                generation.push(Frame::encode_error("The reply could not be saved."));
            }
        }
        generation.finish();
        self.events.publish(
            turn.participants.iter().copied(),
            &UserEvent::GenerationFinished {
                conversation_id: turn.conversation_id.0,
            },
        );
        self.generations.forget_after(&generation, KEEP_FINISHED);
    }
}
