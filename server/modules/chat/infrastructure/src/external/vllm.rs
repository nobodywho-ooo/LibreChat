use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

use chat_application::{
    Delta, HARNESS_ANSWER_TOOL, HARNESS_CANCEL_TOOL, HARNESS_RESULTS_TOOL, HARNESS_STATUS_TOOL,
    LanguageModel, LanguageModelError, ModelEvent, ModelEventStream, ONEDRIVE_IMPORT_TOOL,
    ONEDRIVE_LIST_TOOL, ONEDRIVE_SEARCH_TOOL, PromptMessage, RUN_BASH_TOOL, SPAWN_SUBAGENT_TOOL,
    START_HARNESS_NAME, ToolDefinition, WEB_SEARCH_TOOL,
};
use chat_domain::{
    HarnessRequest, OneDriveRequest, RunBashRequest, SubagentRequest, ToolCall, ToolRequest, WebSearchRequest,
};
use futures::StreamExt;
use futures::stream::{self, BoxStream};
use reqwest::header::AUTHORIZATION;
use serde::Deserialize;
use serde_json::{Value, json};

const WEB_SEARCH: &str = WEB_SEARCH_TOOL.name;
const RUN_BASH: &str = RUN_BASH_TOOL.name;
const ONEDRIVE_SEARCH: &str = ONEDRIVE_SEARCH_TOOL.name;
const ONEDRIVE_LIST: &str = ONEDRIVE_LIST_TOOL.name;
const ONEDRIVE_IMPORT: &str = ONEDRIVE_IMPORT_TOOL.name;
const SPAWN_SUBAGENT: &str = SPAWN_SUBAGENT_TOOL.name;
const START_HARNESS: &str = START_HARNESS_NAME;
const HARNESS_STATUS: &str = HARNESS_STATUS_TOOL.name;
const HARNESS_ANSWER: &str = HARNESS_ANSWER_TOOL.name;
const HARNESS_RESULTS: &str = HARNESS_RESULTS_TOOL.name;
const HARNESS_CANCEL: &str = HARNESS_CANCEL_TOOL.name;

#[derive(Clone)]
pub struct VllmClient {
    http: reqwest::Client,
    completions_url: Arc<str>,
    api_key: Option<Arc<str>>,
    model: Arc<str>,
}

impl VllmClient {
    pub fn new(base_url: &str, api_key: Option<&str>, model: &str) -> Result<Self, reqwest::Error> {
        Ok(Self {
            http: reqwest::Client::builder().build()?,
            completions_url: format!("{}/v1/chat/completions", base_url.trim_end_matches('/')).into(),
            api_key: api_key.map(Into::into),
            model: model.into(),
        })
    }

    async fn post(&self, body: Value) -> Result<reqwest::Response, LanguageModelError> {
        let mut request = self.http.post(&*self.completions_url).json(&body);
        if let Some(key) = &self.api_key {
            request = request.header(AUTHORIZATION, format!("Bearer {key}"));
        }
        let response = request.send().await.map_err(Self::to_model_error)?;
        if !response.status().is_success() {
            return Err(LanguageModelError(format!("vllm answered {}", response.status())));
        }
        Ok(response)
    }

    fn to_model_error(err: impl std::fmt::Display) -> LanguageModelError {
        LanguageModelError(err.to_string())
    }
}

struct OpenAiJson;

impl OpenAiJson {
    fn serialize_messages(prompt: &[PromptMessage]) -> Vec<Value> {
        prompt.iter().map(Self::serialize_message).collect()
    }

    fn serialize_message(message: &PromptMessage) -> Value {
        match message {
            PromptMessage::System(text) => json!({ "role": "system", "content": text }),
            PromptMessage::User(text) => json!({ "role": "user", "content": text }),
            PromptMessage::Assistant { text, tool_calls } if tool_calls.is_empty() => {
                json!({ "role": "assistant", "content": text })
            }
            PromptMessage::Assistant { text, tool_calls } => json!({
                "role": "assistant",
                "content": text,
                "tool_calls": tool_calls.iter().map(Self::serialize_tool_call).collect::<Vec<_>>(),
            }),
            PromptMessage::ToolResult { call_id, content } => {
                json!({ "role": "tool", "tool_call_id": call_id, "content": content })
            }
        }
    }

    fn serialize_tool_call(call: &ToolCall) -> Value {
        let (name, arguments) = ToolCallParser::to_arguments(&call.request);
        json!({
            "id": call.id,
            "type": "function",
            "function": { "name": name, "arguments": arguments.to_string() },
        })
    }

    fn serialize_tool(tool: &ToolDefinition) -> Value {
        let properties: serde_json::Map<String, Value> = tool
            .parameters
            .iter()
            .map(|parameter| {
                let schema = json!({ "type": "string", "description": parameter.description });
                (parameter.name.to_owned(), schema)
            })
            .collect();
        let required: Vec<&str> = tool
            .parameters
            .iter()
            .filter(|parameter| parameter.required)
            .map(|parameter| parameter.name)
            .collect();
        json!({
            "type": "function",
            "function": {
                "name": tool.name,
                "description": tool.description,
                "parameters": { "type": "object", "properties": properties, "required": required },
            },
        })
    }
}

#[derive(Deserialize)]
struct Chunk {
    #[serde(default)]
    choices: Vec<ChunkChoice>,
}

#[derive(Deserialize)]
struct ChunkChoice {
    #[serde(default)]
    delta: ChunkDelta,
}

#[derive(Deserialize, Default)]
struct ChunkDelta {
    content: Option<String>,
    reasoning_content: Option<String>,
    reasoning: Option<String>,
    tool_calls: Option<Vec<ChunkToolCall>>,
}

#[derive(Deserialize)]
struct ChunkToolCall {
    index: usize,
    id: Option<String>,
    function: Option<ChunkFunction>,
}

#[derive(Deserialize)]
struct ChunkFunction {
    name: Option<String>,
    arguments: Option<String>,
}

#[derive(Deserialize)]
struct WebSearchArguments {
    query: String,
}

#[derive(Deserialize)]
struct RunBashArguments {
    command: String,
}

#[derive(Deserialize)]
struct OneDriveListArguments {
    folder: Option<String>,
}

#[derive(Deserialize)]
struct OneDriveImportArguments {
    file: String,
    path: Option<String>,
}

#[derive(Deserialize)]
struct SpawnSubagentArguments {
    task: String,
}

#[derive(Deserialize)]
struct StartHarnessArguments {
    harness: String,
    inputs: Value,
}

#[derive(Deserialize)]
struct HarnessRunArguments {
    run: String,
}

#[derive(Deserialize)]
struct HarnessAnswerArguments {
    run: String,
    text: String,
}

#[derive(Default)]
struct PendingToolCall {
    id: String,
    name: String,
    arguments: String,
}

impl PendingToolCall {
    fn append(&mut self, part: ChunkToolCall) {
        if let Some(id) = part.id {
            self.id.push_str(&id);
        }
        if let Some(function) = part.function {
            self.name.push_str(function.name.as_deref().unwrap_or_default());
            self.arguments
                .push_str(function.arguments.as_deref().unwrap_or_default());
        }
    }

    fn into_tool_call(self) -> Result<ToolCall, LanguageModelError> {
        let request = ToolCallParser::parse(&self.name, &self.arguments)?;
        Ok(ToolCall { id: self.id, request })
    }
}

pub(crate) struct ToolCallParser;

impl ToolCallParser {
    pub(crate) fn parse(name: &str, arguments: &str) -> Result<ToolRequest, LanguageModelError> {
        let request = match name {
            WEB_SEARCH => {
                let arguments: WebSearchArguments = Self::parse_arguments(arguments)?;
                ToolRequest::WebSearch(WebSearchRequest {
                    query: arguments.query,
                })
            }
            RUN_BASH => {
                let arguments: RunBashArguments = Self::parse_arguments(arguments)?;
                ToolRequest::RunBash(RunBashRequest {
                    command: arguments.command,
                })
            }
            ONEDRIVE_SEARCH => {
                let arguments: WebSearchArguments = Self::parse_arguments(arguments)?;
                ToolRequest::OneDrive(OneDriveRequest::Search {
                    query: arguments.query,
                })
            }
            ONEDRIVE_LIST => {
                let arguments: OneDriveListArguments = Self::parse_arguments(arguments)?;
                ToolRequest::OneDrive(OneDriveRequest::List {
                    folder: arguments.folder,
                })
            }
            ONEDRIVE_IMPORT => {
                let arguments: OneDriveImportArguments = Self::parse_arguments(arguments)?;
                ToolRequest::OneDrive(OneDriveRequest::Import {
                    file: arguments.file,
                    path: arguments.path,
                })
            }
            SPAWN_SUBAGENT => {
                let arguments: SpawnSubagentArguments = Self::parse_arguments(arguments)?;
                ToolRequest::SpawnSubagent(SubagentRequest { task: arguments.task })
            }
            START_HARNESS => {
                let arguments: StartHarnessArguments = Self::parse_arguments(arguments)?;
                // The schema asks for a JSON string, but models often send the object itself.
                let inputs = match arguments.inputs {
                    Value::String(text) => text,
                    other => other.to_string(),
                };
                ToolRequest::Harness(HarnessRequest::Start {
                    harness: arguments.harness,
                    inputs,
                })
            }
            HARNESS_STATUS => {
                let arguments: HarnessRunArguments = Self::parse_arguments(arguments)?;
                ToolRequest::Harness(HarnessRequest::Status { run: arguments.run })
            }
            HARNESS_ANSWER => {
                let arguments: HarnessAnswerArguments = Self::parse_arguments(arguments)?;
                ToolRequest::Harness(HarnessRequest::Answer {
                    run: arguments.run,
                    text: arguments.text,
                })
            }
            HARNESS_RESULTS => {
                let arguments: HarnessRunArguments = Self::parse_arguments(arguments)?;
                ToolRequest::Harness(HarnessRequest::Results { run: arguments.run })
            }
            HARNESS_CANCEL => {
                let arguments: HarnessRunArguments = Self::parse_arguments(arguments)?;
                ToolRequest::Harness(HarnessRequest::Cancel { run: arguments.run })
            }
            other => {
                return Err(LanguageModelError(format!(
                    "model called an unknown tool {other}"
                )));
            }
        };
        Ok(request)
    }

    pub(crate) fn to_arguments(request: &ToolRequest) -> (&'static str, Value) {
        match request {
            ToolRequest::WebSearch(WebSearchRequest { query }) => (WEB_SEARCH, json!({ "query": query })),
            ToolRequest::RunBash(RunBashRequest { command }) => (RUN_BASH, json!({ "command": command })),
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

    fn parse_arguments<T: serde::de::DeserializeOwned>(arguments: &str) -> Result<T, LanguageModelError> {
        serde_json::from_str(arguments).map_err(VllmClient::to_model_error)
    }
}

#[derive(Deserialize)]
struct Completion {
    choices: Vec<CompletionChoice>,
}

#[derive(Deserialize)]
struct CompletionChoice {
    message: CompletionMessage,
}

#[derive(Deserialize)]
struct CompletionMessage {
    content: Option<String>,
}

enum Line {
    Chunk(Chunk),
    Done,
    Ignored,
}

impl Line {
    fn parse(line: &[u8]) -> Result<Self, LanguageModelError> {
        let Some(data) = line.strip_prefix(b"data:") else {
            return Ok(Self::Ignored);
        };
        let data = data.trim_ascii();
        if data == b"[DONE]" {
            return Ok(Self::Done);
        }
        serde_json::from_slice(data)
            .map(Self::Chunk)
            .map_err(VllmClient::to_model_error)
    }
}

struct SseReader {
    bytes: BoxStream<'static, reqwest::Result<bytes::Bytes>>,
    buffer: Vec<u8>,
    ready: VecDeque<Result<ModelEvent, LanguageModelError>>,
    tool_calls: BTreeMap<usize, PendingToolCall>,
    done: bool,
}

impl SseReader {
    fn new(bytes: BoxStream<'static, reqwest::Result<bytes::Bytes>>) -> Self {
        Self {
            bytes,
            buffer: Vec::new(),
            ready: VecDeque::new(),
            tool_calls: BTreeMap::new(),
            done: false,
        }
    }

    async fn read_next(mut self) -> Option<(Result<ModelEvent, LanguageModelError>, Self)> {
        loop {
            if let Some(event) = self.ready.pop_front() {
                return Some((event, self));
            }
            if self.done {
                return None;
            }
            if let Some(end) = self.buffer.iter().position(|&b| b == b'\n') {
                let line: Vec<u8> = self.buffer.drain(..=end).collect();
                self.read_line(line.trim_ascii_end());
                continue;
            }
            match self.bytes.next().await {
                Some(Ok(bytes)) => self.buffer.extend_from_slice(&bytes),
                Some(Err(err)) => self.fail(VllmClient::to_model_error(err)),
                None => {
                    let line = std::mem::take(&mut self.buffer);
                    self.read_line(line.trim_ascii_end());
                    self.finish();
                }
            }
        }
    }

    fn read_line(&mut self, line: &[u8]) {
        match Line::parse(line) {
            Ok(Line::Chunk(chunk)) => self.read_chunk(chunk),
            Ok(Line::Done) => self.finish(),
            Ok(Line::Ignored) => {}
            Err(err) => self.fail(err),
        }
    }

    fn read_chunk(&mut self, chunk: Chunk) {
        for choice in chunk.choices {
            let delta = choice.delta;
            if let Some(think) = delta.reasoning_content.or(delta.reasoning)
                && !think.is_empty()
            {
                self.ready.push_back(Ok(ModelEvent::Delta(Delta::Think(think))));
            }
            if let Some(text) = delta.content
                && !text.is_empty()
            {
                self.ready.push_back(Ok(ModelEvent::Delta(Delta::Text(text))));
            }
            for part in delta.tool_calls.unwrap_or_default() {
                self.tool_calls.entry(part.index).or_default().append(part);
            }
        }
    }

    fn finish(&mut self) {
        if self.done {
            return;
        }
        for pending in std::mem::take(&mut self.tool_calls).into_values() {
            self.ready
                .push_back(pending.into_tool_call().map(ModelEvent::ToolCall));
        }
        self.done = true;
    }

    fn fail(&mut self, err: LanguageModelError) {
        self.ready.push_back(Err(err));
        self.done = true;
    }
}

impl LanguageModel for VllmClient {
    async fn stream(
        &self,
        prompt: Vec<PromptMessage>,
        tools: &[ToolDefinition],
    ) -> Result<ModelEventStream, LanguageModelError> {
        let mut body = json!({
            "model": &*self.model,
            "messages": OpenAiJson::serialize_messages(&prompt),
            "stream": true,
        });
        if !tools.is_empty() {
            body["tools"] = tools.iter().map(OpenAiJson::serialize_tool).collect();
        }
        let response = self.post(body).await?;
        let reader = SseReader::new(response.bytes_stream().boxed());
        Ok(stream::unfold(reader, SseReader::read_next).boxed())
    }

    async fn generate(
        &self,
        prompt: Vec<PromptMessage>,
        schema: Option<&str>,
    ) -> Result<String, LanguageModelError> {
        let mut body = json!({
            "model": &*self.model,
            "messages": OpenAiJson::serialize_messages(&prompt),
        });
        if let Some(schema) = schema {
            let schema: Value = serde_json::from_str(schema).map_err(Self::to_model_error)?;
            // vLLM holds the answer to the schema while decoding.
            body["response_format"] = json!({
                "type": "json_schema",
                "json_schema": { "name": "answer", "schema": schema },
            });
        }
        let response = self.post(body).await?;
        let completion: Completion = response.json().await.map_err(Self::to_model_error)?;
        Ok(completion
            .choices
            .into_iter()
            .next()
            .and_then(|c| c.message.content)
            .unwrap_or_default())
    }

    async fn complete(&self, prompt: Vec<PromptMessage>) -> Result<String, LanguageModelError> {
        let response = self
            .post(json!({
                "model": &*self.model,
                "messages": OpenAiJson::serialize_messages(&prompt),
                // Titles need no reasoning; templates without this switch ignore it.
                "chat_template_kwargs": { "enable_thinking": false },
            }))
            .await?;
        let completion: Completion = response.json().await.map_err(Self::to_model_error)?;
        Ok(completion
            .choices
            .into_iter()
            .next()
            .and_then(|c| c.message.content)
            .unwrap_or_default())
    }
}
