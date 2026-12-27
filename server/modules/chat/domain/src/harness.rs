use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct HarnessSpec {
    pub name: String,
    pub description: String,
    pub inputs: String,
    pub workflow: String,
    pub task_queue: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct HarnessRunId(pub Uuid);

impl HarnessRunId {
    pub fn new() -> Self {
        Self(Uuid::now_v7())
    }

    pub fn parse(raw: &str) -> Option<Self> {
        Uuid::parse_str(raw.trim()).ok().map(Self)
    }
}

impl Default for HarnessRunId {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Display for HarnessRunId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum HarnessState {
    Running,
    WaitingForAnswer,
    Done,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct HarnessStatus {
    pub state: HarnessState,
    pub phase: String,
    pub progress: Option<u8>,
    pub question: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct HarnessResult {
    pub summary: String,
    pub outputs: Vec<String>,
    pub open_questions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum HarnessRequest {
    Start { harness: String, inputs: String },
    Status { run: String },
    Answer { run: String, text: String },
    Results { run: String },
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum HarnessOutput {
    Started { run: HarnessRunId, harness: String },
    Status(HarnessStatus),
    Answered,
    Results(HarnessResult),
    NotFinished(HarnessStatus),
    UnknownHarness,
    InvalidInputs(String),
    NotFound,
}
