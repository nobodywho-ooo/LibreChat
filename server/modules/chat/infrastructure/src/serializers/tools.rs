use chat_domain::{CodeRun, ConversationId, MessageId, Tool, ToolCall, ToolOutcome, ToolOutput, ToolRequest};
use serde_json::{Value, json};

const WEB_SEARCH: &str = "web_search";
const EXECUTE_CODE: &str = "execute_code";
const ONEDRIVE_SEARCH: &str = "onedrive_search";
const ONEDRIVE_LIST: &str = "onedrive_list";
const ONEDRIVE_IMPORT: &str = "onedrive_import";

#[derive(Debug, thiserror::Error)]
#[error("unknown tool")]
pub(crate) struct UnknownTool;

pub(crate) struct ToolSerializer;

impl ToolSerializer {
    pub(crate) fn deserialize(name: &str) -> Result<Tool, UnknownTool> {
        match name {
            WEB_SEARCH => Ok(Tool::WebSearch),
            EXECUTE_CODE => Ok(Tool::RunCode),
            _ => Err(UnknownTool),
        }
    }

    pub(crate) fn serialize_started(call: &ToolCall) -> Value {
        let (name, arguments) = Self::describe_request(&call.request);
        json!({
            "id": call.id,
            "type": "tool_call",
            "name": name,
            "args": arguments.to_string(),
        })
    }

    pub(crate) fn serialize_finished(call: &ToolCall, outcome: &ToolOutcome) -> Value {
        let (name, _) = Self::describe_request(&call.request);
        let mut tool_call = Self::serialize_started(call);
        tool_call["output"] = json!(Self::summarize_outcome(name, outcome));
        tool_call["progress"] = json!(1);
        tool_call
    }

    pub(crate) fn serialize_part(call: &ToolCall, outcome: Option<&ToolOutcome>) -> Value {
        let tool_call = match outcome {
            Some(outcome) => Self::serialize_finished(call, outcome),
            None => Self::serialize_started(call),
        };
        json!({ "type": "tool_call", "tool_call": tool_call })
    }

    pub(crate) fn serialize_attachment(
        conversation_id: ConversationId,
        message_id: MessageId,
        ordinal: usize,
        call: &ToolCall,
        output: &ToolOutput,
    ) -> Option<Value> {
        let ToolOutput::WebSearch { sources } = output else {
            return None;
        };
        let organic: Vec<Value> = sources
            .iter()
            .enumerate()
            .map(|(index, source)| {
                json!({
                    "title": source.title,
                    "link": source.url,
                    "snippet": source.snippet,
                    "position": index + 1,
                })
            })
            .collect();
        Some(json!({
            "type": WEB_SEARCH,
            "messageId": message_id.to_string(),
            "conversationId": conversation_id.to_string(),
            "toolCallId": call.id,
            "web_search": { "turn": ordinal, "organic": organic },
        }))
    }

    fn describe_request(request: &ToolRequest) -> (&'static str, Value) {
        match request {
            ToolRequest::WebSearch { query } => (WEB_SEARCH, json!({ "query": query })),
            ToolRequest::RunPython { code } => (EXECUTE_CODE, json!({ "lang": "py", "code": code })),
            ToolRequest::RunBash { command } => (EXECUTE_CODE, json!({ "lang": "bash", "code": command })),
            ToolRequest::OneDriveSearch { query } => (ONEDRIVE_SEARCH, json!({ "query": query })),
            ToolRequest::OneDriveList { folder } => (ONEDRIVE_LIST, json!({ "folder": folder })),
            ToolRequest::OneDriveImport { file, path } => {
                (ONEDRIVE_IMPORT, json!({ "file": file, "path": path }))
            }
        }
    }

    // The client marks a call failed when its output starts with "Error processing tool".
    fn summarize_outcome(name: &str, outcome: &ToolOutcome) -> String {
        match outcome {
            ToolOutcome::Succeeded(ToolOutput::WebSearch { sources }) => {
                format!("Found {} sources.", sources.len())
            }
            ToolOutcome::Succeeded(ToolOutput::RunPython(run) | ToolOutput::RunBash(run)) => {
                Self::summarize_code_run(run)
            }
            ToolOutcome::Succeeded(ToolOutput::OneDriveItems(listing)) => listing
                .items
                .iter()
                .map(|item| item.name.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
            ToolOutcome::Succeeded(ToolOutput::OneDriveImport { name: file, run }) => match run.exit_code {
                Some(0) => format!("Saved {file} as {}", run.stdout.trim()),
                _ => format!("Error processing tool {name}: {}", run.stderr.trim()),
            },
            ToolOutcome::Succeeded(ToolOutput::OneDriveUnavailable(_)) => {
                format!("Error processing tool {name}: OneDrive is not connected")
            }
            ToolOutcome::Failed => format!("Error processing tool {name}"),
        }
    }

    fn summarize_code_run(run: &CodeRun) -> String {
        let mut summary = format!("{}{}", run.stdout, run.stderr);
        if run.timed_out {
            summary.push_str("\nThe run was stopped at the time limit.");
        } else if let Some(code) = run.exit_code.filter(|code| *code != 0) {
            summary.push_str(&format!("\nExit code {code}"));
        }
        summary
    }
}
