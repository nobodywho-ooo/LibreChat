use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use chat_application::{
    AnswerHarnessRunError, CancelHarnessRunError, CodeSandbox, HarnessError, HarnessRunKey,
    HarnessRunService, HarnessRunToken, HarnessRuntime, HarnessStart, ReportHarnessRunError, SkillCatalog,
    StartHarnessRun,
};
use chat_domain::{HarnessEntry, HarnessResult, HarnessRunId, HarnessSpec, HarnessStatus};
use chrono::{TimeDelta, Utc};
use serde_json::Value;
use shared_application::Db;
use shared_domain::{Actor, ProjectId};

use crate::{PgConversationRepository, PgHarnessRunRepository};

const SANDBOX_SKILLS: &str = "/opt/skills";
const STARTUP_GRACE_SECS: i64 = 30;
const REPORT_EXIT: &str = r#"import json, os, sys, urllib.request
code, log = sys.argv[1], sys.argv[2]
try:
    tail = open(log, errors="replace").read()[-800:].strip()
except OSError:
    tail = ""
error = f"the harness exited with code {code}" + (f":\n{tail}" if tail else "")
request = urllib.request.Request(
    f"{os.environ['HARNESS_API_URL']}/api/harness-runs/{os.environ['HARNESS_RUN_ID']}/fail",
    data=json.dumps({"error": error}).encode(), method="POST",
    headers={"X-Harness-Token": os.environ["HARNESS_RUN_TOKEN"], "Content-Type": "application/json"})
try:
    urllib.request.urlopen(request, timeout=30).close()
except Exception:
    pass"#;
const STOPPED: &str = "the harness stopped without finishing; its sandbox may have restarted";

#[derive(Debug, Clone)]
pub struct HarnessSettings {
    pub skills_dir: PathBuf,
    pub api_url: String,
}

#[derive(Clone)]
pub struct SandboxHarnessRuntime<C: CodeSandbox, S: SkillCatalog> {
    db: Db,
    runs: HarnessRunService<PgHarnessRunRepository, PgConversationRepository>,
    sandbox: C,
    skills: S,
    api_url: Arc<str>,
}

impl<C: CodeSandbox, S: SkillCatalog> SandboxHarnessRuntime<C, S> {
    pub fn new(db: Db, sandbox: C, skills: S, api_url: &str) -> Self {
        Self {
            db,
            runs: HarnessRunService::new(PgHarnessRunRepository, PgConversationRepository),
            sandbox,
            skills,
            api_url: api_url.trim_end_matches('/').into(),
        }
    }

    async fn launch(
        &self,
        project: ProjectId,
        run: HarnessRunId,
        token: &HarnessRunToken,
        entry: &HarnessEntry,
    ) -> Result<(), HarnessError> {
        let command = Self::build_launch_command(run, token, &self.api_url, entry);
        let launched = self
            .sandbox
            .run_bash(project, &command)
            .await
            .map_err(Self::to_error)?;
        if launched.exit_code != Some(0) {
            return Err(HarnessError::Failed(format!(
                "the harness did not start: {}",
                launched.stderr.trim()
            )));
        }
        Ok(())
    }

    fn build_launch_command(
        run: HarnessRunId,
        token: &HarnessRunToken,
        api_url: &str,
        entry: &HarnessEntry,
    ) -> String {
        let script = format!(
            r#"echo $$ > {pid_file}
export HARNESS_RUN_ID={run} HARNESS_RUN_TOKEN={token} HARNESS_API_URL={api_url}
cd /workspace
python3 {entry}
code=$?
python3 - "$code" "/tmp/harness-runs/$HARNESS_RUN_ID.log" <<'REPORT'
{report_exit}
REPORT
rm -f {pid_file}
"#,
            report_exit = REPORT_EXIT,
            pid_file = Self::locate_pid_file(run),
            run = Self::quote_shell(&run.to_string()),
            token = Self::quote_shell(&token.0),
            api_url = Self::quote_shell(api_url),
            entry = Self::quote_shell(&format!("{SANDBOX_SKILLS}/{}", entry.as_str())),
        );
        format!(
            r#"mkdir -p /tmp/harness-runs
nohup python3 -c 'import os, sys; os.setsid(); os.execvp("sh", ["sh", "-c", sys.argv[1]])' {script} \
  > /tmp/harness-runs/{run}.log 2>&1 < /dev/null &"#,
            script = Self::quote_shell(&script),
        )
    }

    // The harness's session leader writes its pid here, which is also its process group.
    fn locate_pid_file(run: HarnessRunId) -> String {
        format!("/tmp/harness-runs/{run}.pid")
    }

    fn build_alive_command(run: HarnessRunId) -> String {
        let pid_file = Self::locate_pid_file(run);
        format!(r#"test -f {pid_file} && kill -0 "$(cat {pid_file})" 2>/dev/null"#)
    }

    fn build_stop_command(run: HarnessRunId) -> String {
        let pid_file = Self::locate_pid_file(run);
        format!(r#"pid=$(cat {pid_file} 2>/dev/null) && kill -TERM -- "-$pid" 2>/dev/null; rm -f {pid_file}"#)
    }

    // Marks runs failed whose process is gone, as after their sandbox restarted; a process that
    // exits by itself reports its own end. A sandbox that cannot be reached leaves the run be.
    pub async fn fail_stopped_runs(&self) -> Result<(), HarnessError> {
        let started_before = Utc::now() - TimeDelta::seconds(STARTUP_GRACE_SECS);
        let mut tx = self.db.read(Actor::System).await.map_err(Self::to_error)?;
        let active = self
            .runs
            .list_active(&mut tx, started_before)
            .await
            .map_err(Self::to_error)?;
        tx.commit(()).await.map_err(Self::to_error)?.into_inner();
        for run in active {
            let checked = self
                .sandbox
                .run_bash(run.project_id(), &Self::build_alive_command(run.id()))
                .await;
            match checked {
                Ok(checked) if checked.exit_code == Some(0) => {}
                Ok(_) => {
                    let mut tx = self.db.write(Actor::System).await.map_err(Self::to_error)?;
                    let failed = self.runs.fail(&mut tx, run.id(), STOPPED.to_owned()).await;
                    match failed {
                        Ok(())
                        | Err(ReportHarnessRunError::Rejected(_) | ReportHarnessRunError::NotFound) => {}
                        Err(ReportHarnessRunError::Database(err)) => return Err(Self::to_error(err)),
                    }
                    tx.commit(()).await.map_err(Self::to_error)?.into_inner();
                }
                Err(err) => {
                    tracing::warn!(error = %err, run = %run.id(), "checking a harness run's process failed");
                }
            }
        }
        Ok(())
    }

    // The run is cancelled whatever happens here; its token no longer opens it either way.
    pub async fn stop_process(&self, project: ProjectId, run: HarnessRunId) {
        if let Err(err) = self
            .sandbox
            .run_bash(project, &Self::build_stop_command(run))
            .await
        {
            tracing::warn!(error = %err, %run, "stopping a cancelled harness failed");
        }
    }

    pub async fn watch(self, every: Duration) {
        let mut ticks = tokio::time::interval(every);
        loop {
            ticks.tick().await;
            if let Err(err) = self.fail_stopped_runs().await {
                tracing::warn!(error = %err, "checking harness runs failed");
            }
        }
    }

    fn quote_shell(value: &str) -> String {
        format!("'{}'", value.replace('\'', r"'\''"))
    }

    fn to_error(err: impl std::fmt::Display) -> HarnessError {
        HarnessError::Failed(err.to_string())
    }
}

impl<C: CodeSandbox, S: SkillCatalog> HarnessRuntime for SandboxHarnessRuntime<C, S> {
    async fn list_harnesses(&self) -> Vec<HarnessSpec> {
        self.skills
            .list_skills()
            .await
            .into_iter()
            .filter_map(|skill| skill.harness().cloned())
            .collect()
    }

    async fn start(&self, start: HarnessStart) -> Result<(), HarnessError> {
        let inputs: Value = serde_json::from_str(&start.inputs)
            .map_err(|err| HarnessError::InvalidInputs(err.to_string()))?;
        if !inputs.is_object() {
            return Err(HarnessError::InvalidInputs(
                "the inputs must be a JSON object".to_owned(),
            ));
        }
        let project = start
            .project
            .ok_or_else(|| HarnessError::InvalidInputs("harnesses run in a project".to_owned()))?;
        let mut tx = self.db.write(Actor::System).await.map_err(Self::to_error)?;
        let started = self
            .runs
            .start(
                &mut tx,
                StartHarnessRun {
                    id: start.key.run,
                    started_by: start.user,
                    conversation_id: start.key.conversation,
                    project_id: project,
                    harness: start.spec.name,
                    inputs: inputs.to_string(),
                    allowed_tools: start.spec.allowed_tools.clone(),
                },
            )
            .await
            .map_err(Self::to_error)?;
        tx.commit(()).await.map_err(Self::to_error)?.into_inner();
        if let Err(err) = self
            .launch(project, start.key.run, &started.token, &start.spec.entry)
            .await
        {
            let mut tx = self.db.write(Actor::System).await.map_err(Self::to_error)?;
            self.runs
                .fail(&mut tx, start.key.run, err.to_string())
                .await
                .map_err(Self::to_error)?;
            tx.commit(()).await.map_err(Self::to_error)?.into_inner();
            return Err(err);
        }
        Ok(())
    }

    async fn find_status(&self, key: HarnessRunKey) -> Result<Option<HarnessStatus>, HarnessError> {
        let mut tx = self.db.read(Actor::System).await.map_err(Self::to_error)?;
        let run = self
            .runs
            .find_in_conversation(&mut tx, key.conversation, key.run)
            .await
            .map_err(Self::to_error)?;
        let status = run.map(|run| run.to_status());
        Ok(tx.commit(status).await.map_err(Self::to_error)?.into_inner())
    }

    async fn send_answer(&self, key: HarnessRunKey, text: &str) -> Result<bool, HarnessError> {
        let mut tx = self.db.write(Actor::System).await.map_err(Self::to_error)?;
        let answered = match self
            .runs
            .answer(&mut tx, key.conversation, key.run, text.to_owned())
            .await
        {
            Ok(()) => true,
            Err(AnswerHarnessRunError::NotFound | AnswerHarnessRunError::Rejected(_)) => false,
            Err(AnswerHarnessRunError::Database(err)) => return Err(Self::to_error(err)),
        };
        Ok(tx.commit(answered).await.map_err(Self::to_error)?.into_inner())
    }

    async fn find_result(&self, key: HarnessRunKey) -> Result<Option<HarnessResult>, HarnessError> {
        let mut tx = self.db.read(Actor::System).await.map_err(Self::to_error)?;
        let run = self
            .runs
            .find_in_conversation(&mut tx, key.conversation, key.run)
            .await
            .map_err(Self::to_error)?;
        let result = run.and_then(|run| run.result().cloned());
        Ok(tx.commit(result).await.map_err(Self::to_error)?.into_inner())
    }

    async fn cancel(&self, key: HarnessRunKey) -> Result<bool, HarnessError> {
        let mut tx = self.db.write(Actor::System).await.map_err(Self::to_error)?;
        let cancelled = match self.runs.cancel(&mut tx, key.conversation, key.run).await {
            Ok(run) => run,
            Err(CancelHarnessRunError::NotFound | CancelHarnessRunError::Rejected(_)) => return Ok(false),
            Err(CancelHarnessRunError::Database(err)) => return Err(Self::to_error(err)),
        };
        tx.commit(()).await.map_err(Self::to_error)?.into_inner();
        self.stop_process(cancelled.project_id(), key.run).await;
        Ok(true)
    }
}
