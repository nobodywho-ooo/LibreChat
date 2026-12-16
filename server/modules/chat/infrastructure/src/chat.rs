use chat_application::{ConversationService, FeedbackService, ToolService, TurnPorts, TurnService};
use shared_application::Db;

use crate::{
    EngineCodeSandbox, Generations, PgConversationRepository, PgMessageFeedbackRepository,
    PgMessageRepository, TurnRunner, UserEvents, VllmClient, WebSearchClient,
};

#[derive(Clone)]
pub struct ChatTurnPorts;

impl TurnPorts for ChatTurnPorts {
    type Conversations = PgConversationRepository;
    type Messages = PgMessageRepository;
    type Model = VllmClient;
    type Search = WebSearchClient;
    type Sandbox = EngineCodeSandbox;
}

pub type Conversations =
    ConversationService<PgConversationRepository, PgMessageRepository, PgMessageFeedbackRepository>;
pub type Feedbacks =
    FeedbackService<PgConversationRepository, PgMessageRepository, PgMessageFeedbackRepository>;
pub type Turns = TurnService<ChatTurnPorts>;
pub type Runner = TurnRunner<ChatTurnPorts>;

#[derive(Clone)]
pub struct Chat {
    pub(crate) conversations: Conversations,
    pub(crate) feedback: Feedbacks,
    pub(crate) turns: Turns,
    pub(crate) runner: Runner,
    pub(crate) generations: Generations,
    pub(crate) events: UserEvents,
}

impl Chat {
    pub fn new(
        db: Db,
        model: VllmClient,
        web_search: Option<WebSearchClient>,
        sandbox: Option<EngineCodeSandbox>,
    ) -> Self {
        let turns = Turns::new(
            PgConversationRepository,
            PgMessageRepository,
            model,
            ToolService::new(web_search, sandbox),
        );
        let generations = Generations::default();
        let events = UserEvents::default();
        Self {
            conversations: ConversationService::new(
                PgConversationRepository,
                PgMessageRepository,
                PgMessageFeedbackRepository,
            ),
            feedback: FeedbackService::new(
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

impl Chat {
    pub fn build_conversation_service() -> Conversations {
        ConversationService::new(
            PgConversationRepository,
            PgMessageRepository,
            PgMessageFeedbackRepository,
        )
    }
}
