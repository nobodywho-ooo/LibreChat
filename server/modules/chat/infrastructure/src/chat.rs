use std::sync::Arc;

use chat_application::{
    ConversationPorts, ConversationService, FeedbackService, HarnessRunService, HarnessToolService, Toolbox,
    TurnPorts, TurnService,
};
use shared_application::Db;
use tokio::sync::Semaphore;

use crate::{
    EngineCodeSandbox, FsSkillCatalog, Generations, GraphOneDrive, HarnessSettings, PgChatJobs,
    PgConversationRepository, PgHarnessRunRepository, PgMessageFeedbackRepository, PgMessageRepository,
    SandboxHarnessRuntime, TurnRunner, UserEvents, VllmClient, WebSearchClient,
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
    type Harness = SandboxHarnessRuntime<EngineCodeSandbox, FsSkillCatalog>;
    type HarnessRuns = PgHarnessRunRepository;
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
pub type HarnessRuns = HarnessRunService<PgHarnessRunRepository, PgConversationRepository>;
pub type HarnessTools = HarnessToolService<ChatTurnPorts>;
pub type HarnessRuntime = SandboxHarnessRuntime<EngineCodeSandbox, FsSkillCatalog>;

const HARNESS_MODEL_CALLS: usize = 4;

#[derive(Clone)]
pub struct Chat {
    pub(crate) conversations: Conversations,
    pub(crate) feedback: Feedbacks,
    pub(crate) turns: Turns,
    pub(crate) runner: Runner,
    pub(crate) generations: Generations,
    pub(crate) events: UserEvents,
    pub(crate) harness_runs: HarnessRuns,
    pub(crate) harness_tools: HarnessTools,
    pub(crate) harness_runtime: Option<HarnessRuntime>,
    // Harness model calls share the model with chat; this keeps a harness from crowding it out.
    pub(crate) harness_model_calls: Arc<Semaphore>,
}

impl Chat {
    pub fn new(
        db: Db,
        model: VllmClient,
        web_search: Option<WebSearchClient>,
        sandbox: Option<EngineCodeSandbox>,
        onedrive: Option<GraphOneDrive>,
        harnesses: Option<HarnessSettings>,
    ) -> Self {
        let harness = harnesses.zip(sandbox.clone()).map(|(settings, sandbox)| {
            let skills = FsSkillCatalog::new(settings.skills_dir);
            SandboxHarnessRuntime::new(db.clone(), sandbox, skills, &settings.api_url)
        });
        let toolbox = Toolbox::new(model.clone(), web_search, sandbox, onedrive, harness.clone());
        let turns = Turns::new(
            PgConversationRepository,
            PgMessageRepository,
            model.clone(),
            toolbox.clone(),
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
            harness_runs: HarnessRunService::new(PgHarnessRunRepository, PgConversationRepository),
            harness_tools: HarnessToolService::new(model, toolbox),
            harness_runtime: harness,
            harness_model_calls: Arc::new(Semaphore::new(HARNESS_MODEL_CALLS)),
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
