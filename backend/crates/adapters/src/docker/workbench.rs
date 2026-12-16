use async_trait::async_trait;
use bollard::container::LogOutput;
use bollard::exec::{StartExecOptions, StartExecResults};
use bollard::models::{ContainerCreateBody, ExecConfig, HostConfig, Mount as BindMount, MountType};
use bollard::query_parameters::{
    CreateContainerOptionsBuilder, CreateImageOptionsBuilder, RemoveContainerOptionsBuilder,
    StartContainerOptions,
};
use futures::{Stream, StreamExt, TryStreamExt};
use git_compose_application::error::{Error, Result};
use git_compose_application::ports::*;
use std::pin::Pin;
use tokio::io::{AsyncWrite, AsyncWriteExt};

use super::{DockerEngine, docker_error, status_code};
use crate::external;

/// Enough to explain a failure without holding a whole dump in memory.
const STDERR_LIMIT: usize = 64 * 1024;

type Output =
    Pin<Box<dyn Stream<Item = std::result::Result<LogOutput, bollard::errors::Error>> + Send>>;
type Input = Pin<Box<dyn AsyncWrite + Send>>;

pub(super) fn environment(env: &[(String, String)]) -> Vec<String> {
    env.iter().map(|(k, v)| format!("{k}={v}")).collect()
}

pub(super) fn bind(source: &str, target: &str, read_only: bool) -> BindMount {
    BindMount {
        typ: Some(MountType::BIND),
        source: Some(source.into()),
        target: Some(target.into()),
        read_only: Some(read_only),
        ..Default::default()
    }
}

/// Keeps error lines first; the rest only while there is room.
fn collect_stderr(buffer: &mut String, chunk: &[u8]) {
    let text = String::from_utf8_lossy(chunk);
    if buffer.len() < STDERR_LIMIT {
        buffer.push_str(&text);
    } else {
        for line in text
            .lines()
            .filter(|l| l.contains("ERROR:") || l.contains("FATAL:"))
        {
            buffer.push('\n');
            buffer.push_str(line);
        }
    }
}

async fn drain(mut output: Output) -> Result<String> {
    let mut stderr = String::new();
    while let Some(chunk) = output.next().await {
        if let LogOutput::StdErr { message } = chunk.map_err(docker_error)? {
            collect_stderr(&mut stderr, &message);
        }
    }
    Ok(stderr)
}

impl DockerEngine {
    /// Creates a container, pulling the image if the host does not have it.
    pub(super) async fn create(
        &self,
        name: Option<&str>,
        body: ContainerCreateBody,
    ) -> Result<String> {
        let options = || name.map(|n| CreateContainerOptionsBuilder::new().name(n).build());
        match self.docker.create_container(options(), body.clone()).await {
            Ok(created) => return Ok(created.id),
            Err(error) if status_code(&error) != Some(404) => return Err(docker_error(error)),
            Err(_) => {}
        }
        let image = body.image.clone().unwrap_or_default();
        // Without a tag the API would pull every tag of the repository.
        let tagged =
            if image.contains('@') || image.rsplit('/').next().is_some_and(|n| n.contains(':')) {
                image
            } else {
                format!("{image}:latest")
            };
        let pull = CreateImageOptionsBuilder::new().from_image(&tagged).build();
        self.docker
            .create_image(Some(pull), None, None)
            .try_collect::<Vec<_>>()
            .await
            .map_err(docker_error)?;
        self.docker
            .create_container(options(), body)
            .await
            .map(|created| created.id)
            .map_err(docker_error)
    }

    pub(super) async fn start_by_id(&self, id: &str) -> Result<()> {
        self.docker
            .start_container(id, None::<StartContainerOptions>)
            .await
            .map(drop)
            .map_err(docker_error)
    }

    async fn attach(&self, command: &Exec, stdin: bool) -> Result<(String, Output, Input)> {
        let config = ExecConfig {
            cmd: Some(command.argv.clone()),
            env: Some(environment(&command.env)),
            attach_stdin: Some(stdin),
            attach_stdout: Some(true),
            attach_stderr: Some(true),
            ..Default::default()
        };
        let exec = self
            .docker
            .create_exec(&command.container, config)
            .await
            .map_err(docker_error)?;
        match self
            .docker
            .start_exec(&exec.id, None::<StartExecOptions>)
            .await
            .map_err(docker_error)?
        {
            StartExecResults::Attached { output, input } => Ok((exec.id, output, input)),
            StartExecResults::Detached => Err(Error::External("exec detached".into())),
        }
    }

    async fn exit_code(&self, exec_id: &str) -> Result<i64> {
        // The stream can end a moment before the exit code is recorded.
        for _ in 0..100 {
            let state = self
                .docker
                .inspect_exec(exec_id)
                .await
                .map_err(docker_error)?;
            if state.running != Some(true)
                && let Some(code) = state.exit_code
            {
                return Ok(code);
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        Err(Error::External("command did not finish".into()))
    }
}

#[async_trait]
impl ContainerWorkbench for DockerEngine {
    async fn run(&self, spec: &ContainerSpec) -> Result<()> {
        let body = ContainerCreateBody {
            image: Some(spec.image.clone()),
            env: Some(environment(&spec.env)),
            host_config: Some(HostConfig {
                mounts: Some(
                    spec.mounts
                        .iter()
                        .map(|m| bind(&m.source, &m.destination, false))
                        .collect(),
                ),
                network_mode: spec.network.clone(),
                ..Default::default()
            }),
            ..Default::default()
        };
        let id = self.create(Some(&spec.name), body).await?;
        self.start_by_id(&id).await
    }

    async fn discard(&self, name: &str) -> Result<()> {
        let options = RemoveContainerOptionsBuilder::new()
            .force(true)
            .v(true)
            .build();
        match self.docker.remove_container(name, Some(options)).await {
            Err(error) if status_code(&error) != Some(404) => Err(docker_error(error)),
            _ => Ok(()),
        }
    }

    async fn exec(&self, command: &Exec) -> Result<ExecOutput> {
        let (id, output, _input) = self.attach(command, false).await?;
        let stderr = drain(output).await?;
        Ok(ExecOutput {
            exit_code: self.exit_code(&id).await?,
            stderr,
        })
    }

    async fn pipe(&self, from: &Exec, to: &Exec) -> Result<ExecOutput> {
        let (to_id, to_output, mut to_input) = self.attach(to, true).await?;
        let (from_id, mut from_output, _from_input) = self.attach(from, false).await?;

        let forward = async {
            let mut stderr = String::new();
            while let Some(chunk) = from_output.next().await {
                match chunk.map_err(docker_error)? {
                    LogOutput::StdOut { message } => {
                        to_input.write_all(&message).await.map_err(external)?
                    }
                    LogOutput::StdErr { message } => collect_stderr(&mut stderr, &message),
                    _ => {}
                }
            }
            to_input.shutdown().await.map_err(external)?;
            Ok::<_, Error>(stderr)
        };
        // Both directions at once, or full buffers would deadlock.
        let (from_stderr, to_stderr) = tokio::join!(forward, drain(to_output));

        let from_code = self.exit_code(&from_id).await?;
        if from_code != 0 {
            return Err(Error::External(format!(
                "{} exited with {from_code}: {}",
                from.argv.first().map_or("command", String::as_str),
                from_stderr.unwrap_or_default().trim()
            )));
        }
        from_stderr?;
        Ok(ExecOutput {
            stderr: to_stderr?,
            exit_code: self.exit_code(&to_id).await?,
        })
    }
}
