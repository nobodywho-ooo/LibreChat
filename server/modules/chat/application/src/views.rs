use chat_domain::{ConversationId, Message};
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
