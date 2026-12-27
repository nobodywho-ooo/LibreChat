use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HarnessSpec {
    pub name: String,
    pub description: String,
    pub inputs: String,
    pub entry: HarnessEntry,
    pub guide: String,
    pub allowed_tools: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid harness entry {0:?}: it must be a relative path inside the skills folder")]
pub struct InvalidHarnessEntry(pub String);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HarnessEntry(String);

impl HarnessEntry {
    pub fn parse(raw: &str) -> Result<Self, InvalidHarnessEntry> {
        let stays_inside = !raw.contains(['\\', '\0'])
            && raw
                .split('/')
                .all(|part| !part.is_empty() && part != "." && part != "..");
        if stays_inside {
            Ok(Self(raw.to_owned()))
        } else {
            Err(InvalidHarnessEntry(raw.to_owned()))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HarnessState {
    Running,
    WaitingForAnswer,
    Done,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HarnessStatus {
    pub state: HarnessState,
    pub phase: String,
    pub progress: Option<u8>,
    pub question: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HarnessResult {
    pub summary: String,
    pub outputs: Vec<String>,
    pub open_questions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HarnessRequest {
    Start { harness: String, inputs: String },
    Status { run: String },
    Answer { run: String, text: String },
    Results { run: String },
    Cancel { run: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HarnessOutput {
    Started {
        run: HarnessRunId,
        harness: String,
        guide: String,
    },
    Status(HarnessStatus),
    Answered,
    Results(HarnessResult),
    NotFinished(HarnessStatus),
    UnknownHarness,
    InvalidInputs(String),
    Cancelled,
    NotFound,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_entry_is_a_relative_path_that_stays_inside_the_skills_folder() {
        assert_eq!(
            HarnessEntry::parse("hello/harness/main.py").map(|entry| entry.as_str().to_owned()),
            Ok("hello/harness/main.py".to_owned())
        );
        for raw in [
            "",
            "/etc/passwd",
            "hello/../../etc/passwd",
            "hello/./main.py",
            "hello//main.py",
            "hello/",
            "hello\\main.py",
            "hello/main\0.py",
        ] {
            assert_eq!(
                HarnessEntry::parse(raw),
                Err(InvalidHarnessEntry(raw.to_owned())),
                "{raw:?}"
            );
        }
    }
}
