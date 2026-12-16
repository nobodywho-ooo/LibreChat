use std::collections::HashMap;

use bollard::errors::Error as DockerError;
use bollard::models::{
    ContainerCreateBody, HostConfig, Mount, MountType, RestartPolicy, RestartPolicyNameEnum,
};
use bollard::query_parameters::{
    CreateContainerOptionsBuilder, CreateImageOptionsBuilder, InspectImageOptions,
    RemoveContainerOptionsBuilder, RemoveVolumeOptions, StartContainerOptions,
};
use bollard::{API_DEFAULT_VERSION, Docker};
use futures::TryStreamExt;
use projects_application::{SandboxRuntime, SandboxRuntimeError};
use shared_domain::ProjectId;
use shared_infrastructure::SandboxConfig;

const REQUEST_TIMEOUT_SECS: u64 = 120;
const PROJECT_LABEL: &str = "librechat.project_id";
const WORKSPACE: &str = "/workspace";

#[derive(Clone)]
pub struct PodmanSandboxRuntime {
    docker: Docker,
    config: SandboxConfig,
}

impl PodmanSandboxRuntime {
    pub async fn connect(config: SandboxConfig) -> Result<Self, SandboxRuntimeError> {
        // bollard speaks a newer API version than Podman's compat API (and many Docker
        // daemons) accept; negotiating drops to the engine's maximum.
        let docker = Docker::connect_with_socket(&config.socket, REQUEST_TIMEOUT_SECS, API_DEFAULT_VERSION)
            .map_err(Self::to_runtime_error)?
            .negotiate_version()
            .await
            .map_err(Self::to_runtime_error)?;
        Ok(Self { docker, config })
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

    fn to_runtime_error(err: DockerError) -> SandboxRuntimeError {
        SandboxRuntimeError(err.to_string())
    }
}

impl SandboxRuntime for PodmanSandboxRuntime {
    async fn ensure_running(&self, project: ProjectId) -> Result<(), SandboxRuntimeError> {
        let name = Self::format_resource_name(project);
        match self.docker.inspect_container(&name, None).await {
            Ok(_) => {}
            Err(err) if Self::is_status(&err, 404) => {
                self.pull_image_if_missing()
                    .await
                    .map_err(Self::to_runtime_error)?;
                let options = CreateContainerOptionsBuilder::default().name(&name).build();
                let created = self
                    .docker
                    .create_container(Some(options), self.build_container_body(project, &name))
                    .await;
                match created {
                    Ok(_) => {}
                    // Another attempt created it in between; starting it below is all that is left.
                    Err(err) if Self::is_status(&err, 409) => {}
                    Err(err) => return Err(Self::to_runtime_error(err)),
                }
            }
            Err(err) => return Err(Self::to_runtime_error(err)),
        }
        self.docker
            .start_container(&name, None::<StartContainerOptions>)
            .await
            .map_err(Self::to_runtime_error)?;
        Ok(())
    }

    async fn remove(&self, project: ProjectId) -> Result<(), SandboxRuntimeError> {
        let name = Self::format_resource_name(project);
        let options = RemoveContainerOptionsBuilder::default().force(true).build();
        match self.docker.remove_container(&name, Some(options)).await {
            Err(err) if !Self::is_status(&err, 404) => return Err(Self::to_runtime_error(err)),
            _ => {}
        }
        match self
            .docker
            .remove_volume(&name, None::<RemoveVolumeOptions>)
            .await
        {
            Err(err) if !Self::is_status(&err, 404) => Err(Self::to_runtime_error(err)),
            _ => Ok(()),
        }
    }
}
