use chat_domain::{
    CodeRun, ConversationId, HarnessOutput, HarnessRequest, MessageId, OneDriveOutput, OneDriveRequest,
    RunBashRequest, SubagentRequest, Tool, ToolCall, ToolOutcome, ToolOutput, ToolRequest, WebSearchRequest,
};
use serde_json::{Value, json};

const WEB_SEARCH: &str = "web_search";
const EXECUTE_CODE: &str = "execute_code";
const ONEDRIVE_SEARCH: &str = "onedrive_search";
const ONEDRIVE_LIST: &str = "onedrive_list";
const ONEDRIVE_IMPORT: &str = "onedrive_import";
const SPAWN_SUBAGENT: &str = "spawn_subagent";
const START_HARNESS: &str = "start_harness";
const HARNESS_STATUS: &str = "harness_status";
const HARNESS_ANSWER: &str = "harness_answer";
const HARNESS_RESULTS: &str = "harness_results";
const HARNESS_CANCEL: &str = "harness_cancel";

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
        let ToolOutput::WebSearch(sources) = output else {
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
            ToolRequest::WebSearch(WebSearchRequest { query }) => (WEB_SEARCH, json!({ "query": query })),
            ToolRequest::RunBash(RunBashRequest { command }) => {
                (EXECUTE_CODE, json!({ "lang": "bash", "code": command }))
            }
            ToolRequest::OneDrive(OneDriveRequest::Search { query }) => {
                (ONEDRIVE_SEARCH, json!({ "query": query }))
            }
            ToolRequest::OneDrive(OneDriveRequest::List { folder }) => {
                (ONEDRIVE_LIST, json!({ "folder": folder }))
            }
            ToolRequest::OneDrive(OneDriveRequest::Import { file, path }) => {
                (ONEDRIVE_IMPORT, json!({ "file": file, "path": path }))
            }
            ToolRequest::SpawnSubagent(SubagentRequest { task }) => (SPAWN_SUBAGENT, json!({ "task": task })),
            ToolRequest::Harness(HarnessRequest::Start { harness, inputs }) => {
                (START_HARNESS, json!({ "harness": harness, "inputs": inputs }))
            }
            ToolRequest::Harness(HarnessRequest::Status { run }) => (HARNESS_STATUS, json!({ "run": run })),
            ToolRequest::Harness(HarnessRequest::Answer { run, text }) => {
                (HARNESS_ANSWER, json!({ "run": run, "text": text }))
            }
            ToolRequest::Harness(HarnessRequest::Results { run }) => (HARNESS_RESULTS, json!({ "run": run })),
            ToolRequest::Harness(HarnessRequest::Cancel { run }) => (HARNESS_CANCEL, json!({ "run": run })),
        }
    }

    // The client marks a call failed when its output starts with "Error processing tool".
    fn summarize_outcome(name: &str, outcome: &ToolOutcome) -> String {
        match outcome {
            ToolOutcome::Succeeded(ToolOutput::WebSearch(sources)) => {
                format!("Found {} sources.", sources.len())
            }
            ToolOutcome::Succeeded(ToolOutput::RunBash(run)) => Self::summarize_code_run(run),
            ToolOutcome::Succeeded(ToolOutput::OneDrive(OneDriveOutput::Items(listing))) => listing
                .items
                .iter()
                .map(|item| item.name.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
            ToolOutcome::Succeeded(ToolOutput::OneDrive(OneDriveOutput::Imported { name: file, run })) => {
                match run.exit_code {
                    Some(0) => format!("Saved {file} as {}", run.stdout.trim()),
                    _ => format!("Error processing tool {name}: {}", run.stderr.trim()),
                }
            }
            ToolOutcome::Succeeded(ToolOutput::OneDrive(OneDriveOutput::Unavailable(_))) => {
                format!("Error processing tool {name}: OneDrive is not connected")
            }
            ToolOutcome::Succeeded(ToolOutput::Subagent(answer)) => answer.clone(),
            ToolOutcome::Succeeded(ToolOutput::Harness(output)) => Self::summarize_harness(output),
            ToolOutcome::Failed => format!("Error processing tool {name}"),
        }
    }

    fn summarize_harness(output: &HarnessOutput) -> String {
        match output {
            HarnessOutput::Started { run, harness, .. } => format!("Started {harness} as run {run}."),
            HarnessOutput::Status(status) | HarnessOutput::NotFinished(status) => {
                let mut summary = status.phase.clone();
                if let Some(progress) = status.progress {
                    summary.push_str(&format!(" ({progress}%)"));
                }
                if let Some(question) = &status.question {
                    summary.push_str(&format!("\n{question}"));
                }
                summary
            }
            HarnessOutput::Answered => "Answer recorded.".to_owned(),
            HarnessOutput::Results(result) => result.summary.clone(),
            HarnessOutput::UnknownHarness => "Unknown harness.".to_owned(),
            HarnessOutput::InvalidInputs(reason) => format!("Inputs rejected: {reason}"),
            HarnessOutput::Cancelled => "Run stopped.".to_owned(),
            HarnessOutput::NotFound => "Run not found.".to_owned(),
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
