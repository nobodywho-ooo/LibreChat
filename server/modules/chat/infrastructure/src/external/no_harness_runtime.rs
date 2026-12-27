use chat_application::{HarnessError, HarnessRunKey, HarnessRuntime, HarnessStart};
use chat_domain::{HarnessResult, HarnessSpec, HarnessStatus};

// Stands in until harness runs have a runtime; the toolbox is never given one, so the
// harness tools stay off.
#[derive(Clone)]
pub struct NoHarnessRuntime;

impl HarnessRuntime for NoHarnessRuntime {
    async fn list_harnesses(&self) -> Vec<HarnessSpec> {
        Vec::new()
    }

    async fn start(&self, _start: HarnessStart) -> Result<(), HarnessError> {
        Err(Self::fail())
    }

    async fn find_status(&self, _key: HarnessRunKey) -> Result<Option<HarnessStatus>, HarnessError> {
        Err(Self::fail())
    }

    async fn send_answer(&self, _key: HarnessRunKey, _text: &str) -> Result<bool, HarnessError> {
        Err(Self::fail())
    }

    async fn find_result(&self, _key: HarnessRunKey) -> Result<Option<HarnessResult>, HarnessError> {
        Err(Self::fail())
    }
}

impl NoHarnessRuntime {
    fn fail() -> HarnessError {
        HarnessError::Failed("harness runs are not available".to_owned())
    }
}
