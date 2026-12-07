use chat_application::{ConversationService, TurnService};
use shared_application::Db;

use crate::{
    Generations, PgConversationRepository, PgMessageFeedbackRepository, PgMessageRepository, TurnRunner,
    UserEvents, VllmClient,
};

pub type Conversations =
    ConversationService<PgConversationRepository, PgMessageRepository, PgMessageFeedbackRepository>;
pub type Turns = TurnService<PgConversationRepository, PgMessageRepository, VllmClient>;
pub type Runner = TurnRunner<PgConversationRepository, PgMessageRepository, VllmClient>;

#[derive(Clone)]
pub struct Chat {
    pub(crate) conversations: Conversations,
    pub(crate) turns: Turns,
    pub(crate) runner: Runner,
    pub(crate) generations: Generations,
    pub(crate) events: UserEvents,
}

impl Chat {
    pub fn new(db: Db, model: VllmClient) -> Self {
        let turns = TurnService::new(PgConversationRepository, PgMessageRepository, model);
        let generations = Generations::default();
        let events = UserEvents::default();
        Self {
            conversations: ConversationService::new(
                PgConversationRepository,
                PgMessageRepository,
                PgMessageFeedbackRepository,
            ),
            runner: TurnRunner::new(db, turns.clone(), generations.clone(), events.clone()),
            turns,
            generations,
            events,
        }
    }
}
