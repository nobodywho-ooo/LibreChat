use chat_domain::{ConversationId, HarnessMessageKind, HarnessRun, HarnessState, Message};
use chrono::{DateTime, Utc};
use shared_application::PageCursor;
use shared_domain::ProjectId;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConversationView {
    pub id: ConversationId,
    pub title: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub last_message_at: DateTime<Utc>,
    pub project: Option<ProjectId>,
    pub harness: Option<HarnessState>,
}

#[derive(Debug, Clone)]
pub struct HarnessRunView {
    pub run: HarnessRun,
    pub started_by_name: String,
    pub started_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub messages: Vec<HarnessMessageView>,
}

impl HarnessRunView {
    // What the model sees of a run in later turns: its id, so it can ask about it, and
    // the thread the user had with it, which never passed through the model.
    pub fn to_prompt_note(&self) -> String {
        let state = match self.run.to_status().state {
            HarnessState::Running => "running",
            HarnessState::WaitingForAnswer => "waiting for the user's answer",
            HarnessState::Done => "done",
            HarnessState::Failed => "failed",
            HarnessState::Cancelled => "stopped",
        };
        let mut note = format!(
            "[Harness {} as run {}, now {state}. Its thread with the user so far:",
            self.run.harness(),
            self.run.id()
        );
        for message in &self.messages {
            let author = message.author_name.as_deref().unwrap_or("someone");
            let line = match message.kind {
                HarnessMessageKind::Step => format!("step: {}", message.text),
                HarnessMessageKind::Question => format!("it asked: {}", message.text),
                HarnessMessageKind::Answer => format!("{author} answered: {}", message.text),
                HarnessMessageKind::Finished => format!("it finished: {}", message.text),
                HarnessMessageKind::Failed => format!("it failed: {}", message.text),
                HarnessMessageKind::Cancelled => format!("{author} stopped it"),
            };
            note.push_str("\n- ");
            note.push_str(&line);
        }
        if let Some(result) = self.run.result()
            && !result.outputs.is_empty()
        {
            note.push_str(&format!("\nIts files: {}", result.outputs.join(", ")));
        }
        note.push(']');
        note
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HarnessMessageView {
    pub kind: HarnessMessageKind,
    pub text: String,
    pub author_name: Option<String>,
    pub detail: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectFilter {
    Any,
    Only(ProjectId),
    Unassigned,
}

impl ConversationView {
    pub fn to_cursor(&self) -> PageCursor {
        PageCursor {
            at: self.last_message_at,
            id: self.id.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageView {
    pub message: Message,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectBrief {
    pub name: String,
    pub instructions: String,
}

impl ProjectBrief {
    pub fn to_system_prompt(&self, can_run_code: bool) -> String {
        let mut prompt = format!("This conversation is part of the project \"{}\".", self.name);
        prompt.push_str(if can_run_code {
            "\n\nThe project's members keep shared files in /workspace on the project's sandbox \
             machine. When a question could concern a document, data or anything else the members \
             may have provided, look there before answering: list and search the files with \
             run_bash, and read documents with `doc read <file>`. Say which files you used. \
             When you mention a file, link it as [name](</workspace/path/to/file>) so members can \
             open it."
        } else {
            "\n\nThe project's members keep shared files, but running code is turned off in this \
             conversation, so you cannot open them. If a question needs them, say so."
        });
        let instructions = self.instructions.trim();
        if !instructions.is_empty() {
            prompt.push_str("\n\n## Project instructions\n\n");
            prompt.push_str(instructions);
        }
        prompt
    }
}
