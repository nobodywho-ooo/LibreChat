use std::future::Future;

use chat_domain::{
    Conversation, ConversationId, ConversationPolicy, JoinOutcome, Message, MessageId, MessageText,
    PartIndex, ProjectAccess, Reply, Thread, Title, Tool, ToolCall, ToolOutcome, UnknownParent,
};
use futures::StreamExt;
use shared_application::{DbError, Tx};
use shared_domain::{AuditEvent, ProjectId, UserId};

use crate::{
    ChatJobs, ConversationRepository, ConversationView, Delta, LanguageModel, LanguageModelError,
    MessageRepository, ModelEvent, PromptMessage, ToolDefinition, ToolRunner, ToolScope, Toolbox, TurnPorts,
};

const MODEL_FAILED: &str = "The model could not finish this reply.";

const TITLE_INSTRUCTION: &str = "Write a title of at most six words for a conversation that \
     starts with the user's message below. Answer with the title only, without quotes.";

#[derive(Clone)]
pub struct TurnService<P: TurnPorts> {
    conversations: P::Conversations,
    messages: P::Messages,
    model: P::Model,
    tools: Toolbox<P>,
    jobs: P::Jobs,
}

#[derive(Debug, Clone)]
pub struct StartTurn {
    pub conversation_id: Option<ConversationId>,
    pub message_id: MessageId,
    pub parent_id: Option<MessageId>,
    pub text: MessageText,
    pub tools: Vec<Tool>,
    pub project: Option<ProjectId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnEvent<'a> {
    Delta {
        part: PartIndex,
        delta: &'a Delta,
    },
    ToolCallStarted {
        part: PartIndex,
        ordinal: usize,
        call: &'a ToolCall,
    },
    ToolCallFinished {
        part: PartIndex,
        ordinal: usize,
        call: &'a ToolCall,
        outcome: &'a ToolOutcome,
    },
}

#[derive(Default)]
struct StreamedRound {
    text: String,
    tool_calls: Vec<ToolCall>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum RoundEnd {
    ToolsRan,
    Answered,
    Cancelled,
    Failed,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct TurnProgress {
    prompt: Vec<PromptMessage>,
    reply: Reply,
}

impl TurnProgress {
    pub fn into_reply(self, end: RoundEnd) -> Message {
        match end {
            RoundEnd::Answered => self.reply.finish(),
            RoundEnd::ToolsRan | RoundEnd::Cancelled => self.reply.abort(),
            RoundEnd::Failed => self.reply.fail(MODEL_FAILED),
        }
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct StartedTurn {
    pub conversation_id: ConversationId,
    pub is_new_conversation: bool,
    pub participants: Vec<UserId>,
    pub user_message: Message,
    pub reply_id: MessageId,
    user: UserId,
    project: Option<ProjectId>,
    brief: Option<String>,
    prompt: Vec<PromptMessage>,
    tools: Vec<Tool>,
    needs_title: bool,
}

impl StartedTurn {
    pub fn start_progress(&self) -> TurnProgress {
        TurnProgress {
            prompt: self.prompt.clone(),
            reply: Reply::start(self.reply_id, self.conversation_id, self.user_message.id()),
        }
    }

    fn build_title_prompt(&self) -> Vec<PromptMessage> {
        vec![
            PromptMessage::System(TITLE_INSTRUCTION.to_owned()),
            PromptMessage::User(self.user_message.extract_text()),
        ]
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct GeneratedTurn {
    reply: Message,
    title: Option<Title>,
}

impl GeneratedTurn {
    pub fn new(reply: Message, title: Option<Title>) -> Self {
        Self { reply, title }
    }
}

#[derive(Debug)]
pub struct CompletedTurn {
    pub reply: Message,
    pub new_title: Option<Title>,
    pub conversation: ConversationView,
}

#[derive(Debug, thiserror::Error)]
pub enum StartTurnError {
    #[error("forbidden")]
    Forbidden,
    #[error("conversation not found")]
    NotFound,
    #[error("project not found")]
    ProjectNotFound,
    #[error("parent message not found")]
    ParentNotFound,
    #[error("message already exists")]
    AlreadyStarted,
    #[error(transparent)]
    Database(#[from] DbError),
}

#[derive(Debug, thiserror::Error)]
pub enum CompleteTurnError {
    #[error("conversation was deleted")]
    ConversationDeleted,
    #[error(transparent)]
    Database(#[from] DbError),
}

impl<P: TurnPorts> TurnService<P> {
    pub fn new(
        conversations: P::Conversations,
        messages: P::Messages,
        model: P::Model,
        tools: Toolbox<P>,
        jobs: P::Jobs,
    ) -> Self {
        Self {
            conversations,
            messages,
            model,
            tools,
            jobs,
        }
    }

    pub async fn start(&self, tx: &mut Tx, input: StartTurn) -> Result<StartedTurn, StartTurnError> {
        let Some(user) = tx.actor().user_id() else {
            return Err(StartTurnError::Forbidden);
        };
        let (conversation, mut thread, project) = match input.conversation_id {
            Some(id) => {
                let access = self
                    .conversations
                    .find_access_through_project(tx, id, user)
                    .await?;
                let mut conversation = self
                    .conversations
                    .find_for_update(tx, id)
                    .await?
                    .filter(|c| ConversationPolicy::can_post(tx.actor(), c, access))
                    .ok_or(StartTurnError::NotFound)?;
                if conversation.join(user) == JoinOutcome::Joined {
                    self.conversations.insert_participant(tx, id, user).await?;
                }
                let thread = self.messages.load_thread(tx, id).await?;
                let project = self.conversations.find_project(tx, id).await?;
                (conversation, thread, project)
            }
            None => {
                if !ConversationPolicy::can_start_conversation(tx.actor()) {
                    return Err(StartTurnError::Forbidden);
                }
                if let Some(project) = input.project {
                    match self.conversations.find_project_access(tx, project, user).await? {
                        ProjectAccess::None => return Err(StartTurnError::ProjectNotFound),
                        access if !ConversationPolicy::can_place_in_project(tx.actor(), access) => {
                            return Err(StartTurnError::Forbidden);
                        }
                        _ => {}
                    }
                }
                let conversation = Conversation::start(user);
                self.conversations.insert(tx, &conversation).await?;
                if input.project.is_some() {
                    self.conversations
                        .set_project(tx, conversation.id(), input.project)
                        .await?;
                }
                let event = AuditEvent::ConversationCreated {
                    conversation: conversation.id(),
                    project: input.project,
                };
                self.jobs.enqueue_audit_entry(tx, event).await?;
                (conversation, Thread::default(), input.project)
            }
        };

        let user_message = Message::from_user(
            input.message_id,
            conversation.id(),
            input.parent_id,
            user,
            input.text,
        );
        if let Err(UnknownParent) = thread.append(user_message.clone()) {
            return Err(StartTurnError::ParentNotFound);
        }
        if !self.messages.insert_if_absent(tx, &user_message).await? {
            return Err(StartTurnError::AlreadyStarted);
        }
        self.conversations
            .update_last_message_at(tx, conversation.id())
            .await?;

        let tools = self.tools.select_available(&input.tools, project);
        let brief = match project {
            Some(project) => self
                .conversations
                .find_project_brief(tx, project)
                .await?
                .map(|brief| brief.to_system_prompt(tools.contains(&Tool::RunCode))),
            None => None,
        };
        let mut prompt: Vec<PromptMessage> = brief.iter().cloned().map(PromptMessage::System).collect();
        prompt.extend(
            thread
                .collect_branch_to(user_message.id())
                .into_iter()
                .map(PromptMessage::from_message),
        );

        Ok(StartedTurn {
            conversation_id: conversation.id(),
            is_new_conversation: input.conversation_id.is_none(),
            participants: conversation.participants().collect(),
            user_message,
            reply_id: MessageId::new(),
            user,
            brief,
            prompt,
            project,
            tools,
            needs_title: conversation.needs_title(),
        })
    }

    pub async fn generate(
        &self,
        turn: &StartedTurn,
        mut on_event: impl FnMut(TurnEvent<'_>) + Send,
        cancelled: impl Future<Output = ()> + Send,
    ) -> GeneratedTurn {
        let reply = async {
            let mut progress = turn.start_progress();
            tokio::pin!(cancelled);
            loop {
                let end = self
                    .run_round(turn, &mut progress, &mut on_event, cancelled.as_mut())
                    .await;
                if end != RoundEnd::ToolsRan {
                    return progress.into_reply(end);
                }
            }
        };
        let (reply, title) = tokio::join!(reply, self.generate_title(turn));
        GeneratedTurn { reply, title }
    }

    pub async fn run_round(
        &self,
        turn: &StartedTurn,
        progress: &mut TurnProgress,
        on_event: &mut (impl FnMut(TurnEvent<'_>) + Send),
        cancelled: impl Future<Output = ()> + Send,
    ) -> RoundEnd {
        let tools = self.tools.define(&turn.tools, turn.user).await;
        let scope = ToolScope {
            conversation: turn.conversation_id,
            project: turn.project,
            user: turn.user,
            brief: turn.brief.as_deref(),
            tools: &tools,
            spawner: turn
                .tools
                .contains(&Tool::Subagent)
                .then_some(&self.tools as &dyn ToolRunner),
        };
        let round = async {
            let round = self
                .stream_round(progress.prompt.clone(), &tools, &mut progress.reply, on_event)
                .await?;
            if round.tool_calls.is_empty() {
                return Ok(RoundEnd::Answered);
            }
            let results = self
                .tools
                .run_calls(&round.tool_calls, scope, &mut progress.reply, on_event)
                .await;
            progress.prompt.push(PromptMessage::Assistant {
                text: round.text,
                tool_calls: round.tool_calls,
            });
            progress.prompt.extend(results);
            Ok::<_, LanguageModelError>(RoundEnd::ToolsRan)
        };
        tokio::select! {
            () = cancelled => RoundEnd::Cancelled,
            result = round => result.unwrap_or_else(|err| {
                tracing::warn!(error = %err, "reply generation failed");
                RoundEnd::Failed
            }),
        }
    }

    pub async fn generate_title(&self, turn: &StartedTurn) -> Option<Title> {
        if !turn.needs_title {
            return None;
        }
        match self.model.complete(turn.build_title_prompt()).await {
            Ok(raw) => Title::parse_generated(&raw).ok(),
            Err(err) => {
                tracing::warn!(error = %err, "title generation failed");
                None
            }
        }
    }

    pub async fn complete(
        &self,
        tx: &mut Tx,
        generated: GeneratedTurn,
    ) -> Result<CompletedTurn, CompleteTurnError> {
        let id = generated.reply.conversation_id();
        if self.conversations.find_for_update(tx, id).await?.is_none() {
            return Err(CompleteTurnError::ConversationDeleted);
        }
        self.messages.insert_if_absent(tx, &generated.reply).await?;
        let new_title = match generated.title {
            Some(title) if self.conversations.set_title_if_missing(tx, id, &title).await? => Some(title),
            _ => None,
        };
        let conversation = self
            .conversations
            .find_view(tx, id)
            .await?
            .ok_or(CompleteTurnError::ConversationDeleted)?;
        Ok(CompletedTurn {
            reply: generated.reply,
            new_title,
            conversation,
        })
    }

    async fn stream_round(
        &self,
        prompt: Vec<PromptMessage>,
        tools: &[ToolDefinition],
        reply: &mut Reply,
        on_event: &mut (impl FnMut(TurnEvent<'_>) + Send),
    ) -> Result<StreamedRound, LanguageModelError> {
        let mut events = self.model.stream(prompt, tools).await?;
        let mut round = StreamedRound::default();
        while let Some(event) = events.next().await {
            match event? {
                ModelEvent::Delta(delta) => {
                    let part = match &delta {
                        Delta::Text(chunk) => {
                            round.text.push_str(chunk);
                            reply.push_text(chunk)
                        }
                        Delta::Think(chunk) => reply.push_think(chunk),
                    };
                    on_event(TurnEvent::Delta { part, delta: &delta });
                }
                ModelEvent::ToolCall(call) => round.tool_calls.push(call),
            }
        }
        Ok(round)
    }
}
