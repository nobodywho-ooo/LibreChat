use std::collections::VecDeque;
use std::sync::Arc;

use chat_application::{Delta, DeltaStream, LanguageModel, LanguageModelError, PromptMessage, PromptRole};
use futures::StreamExt;
use futures::stream::{self, BoxStream};
use reqwest::header::AUTHORIZATION;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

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

#[derive(Serialize)]
struct OpenAiMessage<'a> {
    role: &'static str,
    content: &'a str,
}

impl<'a> OpenAiMessage<'a> {
    fn from_prompt(message: &'a PromptMessage) -> Self {
        let role = match message.role {
            PromptRole::System => "system",
            PromptRole::User => "user",
            PromptRole::Assistant => "assistant",
        };
        Self {
            role,
            content: &message.text,
        }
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
    Deltas(Vec<Delta>),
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
        let chunk: Chunk = serde_json::from_slice(data).map_err(VllmClient::to_model_error)?;
        let mut deltas = Vec::new();
        for choice in chunk.choices {
            if let Some(think) = choice.delta.reasoning_content.or(choice.delta.reasoning)
                && !think.is_empty()
            {
                deltas.push(Delta::Think(think));
            }
            if let Some(text) = choice.delta.content
                && !text.is_empty()
            {
                deltas.push(Delta::Text(text));
            }
        }
        Ok(Self::Deltas(deltas))
    }
}

struct SseReader {
    bytes: BoxStream<'static, reqwest::Result<bytes::Bytes>>,
    buffer: Vec<u8>,
    ready: VecDeque<Delta>,
    done: bool,
}

impl SseReader {
    async fn read_next(mut self) -> Option<(Result<Delta, LanguageModelError>, Self)> {
        loop {
            if let Some(delta) = self.ready.pop_front() {
                return Some((Ok(delta), self));
            }
            if self.done {
                return None;
            }
            if let Some(end) = self.buffer.iter().position(|&b| b == b'\n') {
                let line: Vec<u8> = self.buffer.drain(..=end).collect();
                match Line::parse(line.trim_ascii_end()) {
                    Ok(Line::Deltas(deltas)) => self.ready.extend(deltas),
                    Ok(Line::Done) => self.done = true,
                    Ok(Line::Ignored) => {}
                    Err(err) => {
                        self.done = true;
                        return Some((Err(err), self));
                    }
                }
                continue;
            }
            match self.bytes.next().await {
                Some(Ok(bytes)) => self.buffer.extend_from_slice(&bytes),
                Some(Err(err)) => {
                    self.done = true;
                    return Some((Err(VllmClient::to_model_error(err)), self));
                }
                None => {
                    self.done = true;
                    if !self.buffer.is_empty() {
                        let line = std::mem::take(&mut self.buffer);
                        if let Ok(Line::Deltas(deltas)) = Line::parse(line.trim_ascii_end()) {
                            self.ready.extend(deltas);
                        }
                    }
                }
            }
        }
    }
}

impl LanguageModel for VllmClient {
    async fn stream(&self, prompt: Vec<PromptMessage>) -> Result<DeltaStream, LanguageModelError> {
        let response = self
            .post(json!({
                "model": &*self.model,
                "messages": prompt.iter().map(OpenAiMessage::from_prompt).collect::<Vec<_>>(),
                "stream": true,
            }))
            .await?;
        let reader = SseReader {
            bytes: response.bytes_stream().boxed(),
            buffer: Vec::new(),
            ready: VecDeque::new(),
            done: false,
        };
        Ok(stream::unfold(reader, SseReader::read_next).boxed())
    }

    async fn complete(&self, prompt: Vec<PromptMessage>) -> Result<String, LanguageModelError> {
        let response = self
            .post(json!({
                "model": &*self.model,
                "messages": prompt.iter().map(OpenAiMessage::from_prompt).collect::<Vec<_>>(),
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
