use std::collections::HashMap;
use std::time::Duration;

use bollard::errors::Error as DockerError;
use bollard::exec::{StartExecOptions, StartExecResults};
use bollard::models::{
    ContainerCreateBody, ExecConfig, HostConfig, Mount, MountType, RestartPolicy, RestartPolicyNameEnum,
};
use bollard::query_parameters::{
    CreateContainerOptionsBuilder, CreateImageOptionsBuilder, InspectImageOptions,
    RemoveContainerOptionsBuilder, RemoveVolumeOptions, StartContainerOptions,
};
use bollard::{API_DEFAULT_VERSION, Docker};
use futures::{StreamExt, TryStreamExt};
use shared_domain::ProjectId;
use tokio::io::AsyncWriteExt;

use crate::SandboxConfig;

const REQUEST_TIMEOUT_SECS: u64 = 120;
const PROJECT_LABEL: &str = "librechat.project_id";
const WORKSPACE: &str = "/workspace";
const TOOLS_PROFILE: &str = "/nix/var/nix/profiles/sandbox";
const IMAGE_PATH: &str =
    "/root/.nix-profile/bin:/nix/var/nix/profiles/default/bin:/nix/var/nix/profiles/default/sbin";
const MAX_OUTPUT_BYTES: usize = 16 * 1024;

#[derive(Debug, thiserror::Error)]
#[error("sandbox engine: {0}")]
pub struct SandboxEngineError(String);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecOutput {
    pub stdout: String,
    pub stderr: String,
    pub exit_code: Option<i64>,
    pub timed_out: bool,
}

#[derive(Clone)]
pub struct SandboxEngine {
    docker: Docker,
    config: SandboxConfig,
}

impl SandboxEngine {
    pub async fn connect(config: SandboxConfig) -> Result<Self, SandboxEngineError> {
        // bollard speaks a newer API version than Podman's compat API (and many Docker
        // daemons) accept; negotiating drops to the engine's maximum.
        let docker = Docker::connect_with_socket(&config.socket, REQUEST_TIMEOUT_SECS, API_DEFAULT_VERSION)
            .map_err(Self::to_engine_error)?
            .negotiate_version()
            .await
            .map_err(Self::to_engine_error)?;
        Ok(Self { docker, config })
    }

    pub async fn ensure_running(&self, project: ProjectId) -> Result<(), SandboxEngineError> {
        let name = Self::format_resource_name(project);
        match self.docker.inspect_container(&name, None).await {
            Ok(_) => {}
            Err(err) if Self::is_status(&err, 404) => {
                self.pull_image_if_missing()
                    .await
                    .map_err(Self::to_engine_error)?;
                let options = CreateContainerOptionsBuilder::default().name(&name).build();
                let created = self
                    .docker
                    .create_container(Some(options), self.build_container_body(project, &name))
                    .await;
                match created {
                    Ok(_) => {}
                    // Another attempt created it in between; starting it below is all that is left.
                    Err(err) if Self::is_status(&err, 409) => {}
                    Err(err) => return Err(Self::to_engine_error(err)),
                }
            }
            Err(err) => return Err(Self::to_engine_error(err)),
        }
        self.docker
            .start_container(&name, None::<StartContainerOptions>)
            .await
            .map_err(Self::to_engine_error)?;
        self.install_tools_if_missing(&name).await
    }

    pub async fn remove(&self, project: ProjectId) -> Result<(), SandboxEngineError> {
        let name = Self::format_resource_name(project);
        let options = RemoveContainerOptionsBuilder::default().force(true).build();
        match self.docker.remove_container(&name, Some(options)).await {
            Err(err) if !Self::is_status(&err, 404) => return Err(Self::to_engine_error(err)),
            _ => {}
        }
        match self
            .docker
            .remove_volume(&name, None::<RemoveVolumeOptions>)
            .await
        {
            Err(err) if !Self::is_status(&err, 404) => Err(Self::to_engine_error(err)),
            _ => Ok(()),
        }
    }

    pub async fn execute(
        &self,
        project: ProjectId,
        command: &[&str],
        stdin: &str,
    ) -> Result<ExecOutput, SandboxEngineError> {
        let name = Self::format_resource_name(project);
        let limit = self.config.run_timeout_secs.to_string();
        let mut cmd = vec!["timeout", "--kill-after=5", limit.as_str()];
        cmd.extend_from_slice(command);
        let run = self.run_exec(&name, &cmd, stdin);
        // `timeout` inside the container ends the command; this only guards against an
        // engine that stops answering.
        let grace = Duration::from_secs(self.config.run_timeout_secs + 30);
        let mut output = tokio::time::timeout(grace, run)
            .await
            .map_err(|_| SandboxEngineError("the container engine did not answer".to_owned()))??;
        // `timeout` exits with 124, or 137 after `--kill-after` had to kill.
        output.timed_out = matches!(output.exit_code, Some(124 | 137));
        Ok(output)
    }

    async fn run_exec(
        &self,
        name: &str,
        command: &[&str],
        stdin: &str,
    ) -> Result<ExecOutput, SandboxEngineError> {
        let exec = self
            .docker
            .create_exec(
                name,
                ExecConfig {
                    cmd: Some(command.iter().map(|part| (*part).to_owned()).collect()),
                    attach_stdin: Some(true),
                    attach_stdout: Some(true),
                    attach_stderr: Some(true),
                    working_dir: Some(WORKSPACE.to_owned()),
                    ..Default::default()
                },
            )
            .await
            .map_err(Self::to_engine_error)?;
        let started = self
            .docker
            .start_exec(&exec.id, None::<StartExecOptions>)
            .await
            .map_err(Self::to_engine_error)?;
        let StartExecResults::Attached {
            mut output,
            mut input,
        } = started
        else {
            return Err(SandboxEngineError("the exec did not attach".to_owned()));
        };
        input
            .write_all(stdin.as_bytes())
            .await
            .map_err(|err| SandboxEngineError(err.to_string()))?;
        input
            .shutdown()
            .await
            .map_err(|err| SandboxEngineError(err.to_string()))?;
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        while let Some(chunk) = output.next().await {
            match chunk.map_err(Self::to_engine_error)? {
                bollard::container::LogOutput::StdOut { message } => {
                    Self::append_capped(&mut stdout, &message)
                }
                bollard::container::LogOutput::StdErr { message } => {
                    Self::append_capped(&mut stderr, &message)
                }
                _ => {}
            }
        }
        let inspected = self
            .docker
            .inspect_exec(&exec.id)
            .await
            .map_err(Self::to_engine_error)?;
        Ok(ExecOutput {
            stdout: String::from_utf8_lossy(&stdout).into_owned(),
            stderr: String::from_utf8_lossy(&stderr).into_owned(),
            exit_code: inspected.exit_code,
            timed_out: false,
        })
    }

    async fn install_tools_if_missing(&self, name: &str) -> Result<(), SandboxEngineError> {
        let script = format!(
            "test -x {TOOLS_PROFILE}/bin/python3 || nix --extra-experimental-features 'nix-command flakes' \
             profile install --profile {TOOLS_PROFILE} {}",
            self.config.python_package
        );
        let output = self.run_exec(name, &["sh", "-c", &script], "").await?;
        if output.exit_code != Some(0) {
            return Err(SandboxEngineError(format!(
                "installing Python failed: {}",
                output.stderr.trim()
            )));
        }
        Ok(())
    }

    fn append_capped(buffer: &mut Vec<u8>, message: &[u8]) {
        let room = MAX_OUTPUT_BYTES.saturating_sub(buffer.len());
        buffer.extend_from_slice(&message[..message.len().min(room)]);
    }

    fn format_resource_name(project: ProjectId) -> String {
        format!("librechat-project-{project}")
    }

    async fn pull_image_if_missing(&self) -> Result<(), DockerError> {
        if self
            .docker
            .inspect_image(&self.config.image, None::<InspectImageOptions>)
            .await
            .is_ok()
        {
            return Ok(());
        }
        let options = CreateImageOptionsBuilder::default()
            .from_image(&self.config.image)
            .build();
        self.docker
            .create_image(Some(options), None, None)
            .try_collect::<Vec<_>>()
            .await?;
        Ok(())
    }

    fn build_container_body(&self, project: ProjectId, name: &str) -> ContainerCreateBody {
        ContainerCreateBody {
            image: Some(self.config.image.clone()),
            cmd: Some(vec!["sleep".to_owned(), "infinity".to_owned()]),
            working_dir: Some(WORKSPACE.to_owned()),
            env: Some(vec![format!("PATH={TOOLS_PROFILE}/bin:{IMAGE_PATH}")]),
            labels: Some(HashMap::from([(PROJECT_LABEL.to_owned(), project.to_string())])),
            host_config: Some(HostConfig {
                memory: Some(self.config.memory_bytes),
                // Equal to `memory`: no swap on top of the limit.
                memory_swap: Some(self.config.memory_bytes),
                nano_cpus: Some(self.config.nano_cpus),
                pids_limit: Some(self.config.pids_limit),
                // Nix in the image runs as root and chowns store paths and switches to
                // its build users; without these it cannot install anything.
                cap_drop: Some(vec!["ALL".to_owned()]),
                cap_add: Some(
                    ["CHOWN", "DAC_OVERRIDE", "FOWNER", "SETUID", "SETGID"]
                        .map(str::to_owned)
                        .to_vec(),
                ),
                security_opt: Some(vec!["no-new-privileges".to_owned()]),
                restart_policy: Some(RestartPolicy {
                    name: Some(RestartPolicyNameEnum::UNLESS_STOPPED),
                    maximum_retry_count: None,
                }),
                mounts: Some(vec![Mount {
                    target: Some(WORKSPACE.to_owned()),
                    source: Some(name.to_owned()),
                    typ: Some(MountType::VOLUME),
                    ..Default::default()
                }]),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    fn is_status(err: &DockerError, status: u16) -> bool {
        matches!(err, DockerError::DockerResponseServerError { status_code, .. } if *status_code == status)
    }

    fn to_engine_error(err: DockerError) -> SandboxEngineError {
        SandboxEngineError(err.to_string())
    }
}
