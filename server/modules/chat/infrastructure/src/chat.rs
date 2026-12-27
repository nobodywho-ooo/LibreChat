use chat_application::{
    ConversationPorts, ConversationService, FeedbackService, Toolbox, TurnPorts, TurnService,
};
use shared_application::Db;

use crate::{
    EngineCodeSandbox, Generations, GraphOneDrive, NoHarnessRuntime, PgChatJobs, PgConversationRepository,
    PgMessageFeedbackRepository, PgMessageRepository, TurnRunner, UserEvents, VllmClient, WebSearchClient,
};

#[derive(Clone)]
pub struct ChatTurnPorts;

impl TurnPorts for ChatTurnPorts {
    type Conversations = PgConversationRepository;
    type Messages = PgMessageRepository;
    type Model = VllmClient;
    type Search = WebSearchClient;
    type Sandbox = EngineCodeSandbox;
    type Drive = GraphOneDrive;
    type Harness = NoHarnessRuntime;
    type Jobs = PgChatJobs;
}

#[derive(Clone)]
pub struct ChatConversationPorts;

impl ConversationPorts for ChatConversationPorts {
    type Conversations = PgConversationRepository;
    type Messages = PgMessageRepository;
    type Feedback = PgMessageFeedbackRepository;
    type Jobs = PgChatJobs;
}

pub type Conversations = ConversationService<ChatConversationPorts>;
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
        onedrive: Option<GraphOneDrive>,
    ) -> Self {
        let turns = Turns::new(
            PgConversationRepository,
            PgMessageRepository,
            model.clone(),
            Toolbox::new(model, web_search, sandbox, onedrive, None),
            PgChatJobs,
        );
        let generations = Generations::default();
        let events = UserEvents::default();
        Self {
            conversations: Self::build_conversation_service(),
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
            PgChatJobs,
        )
    }
}
