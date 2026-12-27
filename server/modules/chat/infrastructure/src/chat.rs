use std::sync::Arc;

use chat_application::{
    ConversationPorts, ConversationService, FeedbackService, StartedTurn, Toolbox, TurnPorts, TurnService,
};
use shared_application::Db;
use shared_domain::Actor;

use crate::{
    EngineCodeSandbox, Frame, Generation, Generations, GraphOneDrive, PgChatJobs, PgConversationRepository,
    PgMessageFeedbackRepository, PgMessageRepository, TemporalError, TemporalHarnessRuntime, TurnInput,
    TurnRunner, TurnWorker, TurnWorkflows, UserEvent, UserEvents, VllmClient, WebSearchClient,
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
    type Harness = TemporalHarnessRuntime;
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
    turn_workflows: Option<TurnWorkflows>,
}

impl Chat {
    pub fn new(
        db: Db,
        model: VllmClient,
        web_search: Option<WebSearchClient>,
        sandbox: Option<EngineCodeSandbox>,
        onedrive: Option<GraphOneDrive>,
        harness: Option<TemporalHarnessRuntime>,
    ) -> Self {
        let turns = Turns::new(
            PgConversationRepository,
            PgMessageRepository,
            model.clone(),
            Toolbox::new(model, web_search, sandbox, onedrive, harness),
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
            turn_workflows: None,
        }
    }

    pub fn attach_turn_workflows(mut self, workflows: TurnWorkflows) -> Self {
        self.turn_workflows = Some(workflows);
        self
    }

    pub fn build_turn_worker(&self) -> Option<Result<TurnWorker, TemporalError>> {
        let workflows = self.turn_workflows.as_ref()?;
        Some(workflows.build_worker(self.runner.clone()))
    }

    pub(crate) fn run_turn(&self, actor: Actor, generation: Arc<Generation>, turn: StartedTurn) {
        let Some(workflows) = self.turn_workflows.clone() else {
            let runner = self.runner.clone();
            tokio::spawn(async move { runner.run(actor, generation, turn).await });
            return;
        };
        generation.push(Frame::encode_created(&turn.user_message));
        let events = self.events.clone();
        tokio::spawn(async move {
            let conversation_id = turn.conversation_id;
            let participants = turn.participants.clone();
            if let Err(err) = workflows.start(TurnInput { actor, turn }).await {
                tracing::error!(error = %err, conversation = %conversation_id, "starting the turn failed");
                generation.push(Frame::encode_error("The reply could not be started."));
                generation.finish();
                events.publish(
                    participants,
                    &UserEvent::GenerationFinished {
                        conversation_id: conversation_id.0,
                    },
                );
            }
        });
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
