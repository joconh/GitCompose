//! Every Docker port, implemented on the Engine API.

mod directories;
mod images;
mod mapping;
mod system;
mod workbench;

use async_trait::async_trait;
use bollard::Docker;
use bollard::query_parameters::{
    InspectContainerOptions, ListContainersOptionsBuilder, LogsOptionsBuilder,
    RestartContainerOptions, StartContainerOptions, StatsOptionsBuilder, StopContainerOptions,
};
use futures::StreamExt;
use futures::stream::BoxStream;
use git_compose_application::error::{Error, Result};
use git_compose_application::ports::*;

use crate::external;

pub use mapping::{runtime_container, stats_sample};

const LOG_TAIL: &str = "100";

#[derive(Clone)]
pub struct DockerEngine {
    docker: Docker,
}

fn status_code(error: &bollard::errors::Error) -> Option<u16> {
    match error {
        bollard::errors::Error::DockerResponseServerError { status_code, .. } => Some(*status_code),
        _ => None,
    }
}

fn docker_error(error: bollard::errors::Error) -> Error {
    if status_code(&error) == Some(404) {
        Error::NotFound(error.to_string())
    } else {
        external(error)
    }
}

impl DockerEngine {
    /// Honours `DOCKER_HOST`; connection problems surface on first use.
    pub fn connect() -> Result<Self> {
        Ok(Self {
            docker: Docker::connect_with_defaults().map_err(external)?,
        })
    }

    async fn list_and_inspect(&self, all: bool, label: String) -> Result<Vec<RuntimeContainer>> {
        let filters = std::collections::HashMap::from([("label", vec![label])]);
        let options = ListContainersOptionsBuilder::new()
            .all(all)
            .filters(&filters)
            .build();
        let summaries = self
            .docker
            .list_containers(Some(options))
            .await
            .map_err(docker_error)?;
        let mut containers = Vec::new();
        for id in summaries.into_iter().filter_map(|s| s.id) {
            match self
                .docker
                .inspect_container(&id, None::<InspectContainerOptions>)
                .await
            {
                Ok(inspected) => containers.push(runtime_container(inspected)),
                // Removed between the two calls.
                Err(error) if status_code(&error) == Some(404) => {}
                Err(error) => return Err(docker_error(error)),
            }
        }
        containers.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(containers)
    }

    async fn require_container(&self, id: &str) -> Result<()> {
        self.docker
            .inspect_container(id, None::<InspectContainerOptions>)
            .await
            .map(drop)
            .map_err(docker_error)
    }
}

#[async_trait]
impl ContainerQuery for DockerEngine {
    async fn in_project(&self, project: &str) -> Result<Vec<RuntimeContainer>> {
        self.list_and_inspect(true, format!("com.docker.compose.project={project}"))
            .await
    }

    async fn running_with_label(&self, key: &str, value: &str) -> Result<Vec<RuntimeContainer>> {
        self.list_and_inspect(false, format!("{key}={value}")).await
    }
}

#[async_trait]
impl ContainerControl for DockerEngine {
    async fn perform(&self, id: &str, action: ContainerAction) -> Result<()> {
        let result = match action {
            ContainerAction::Start => self
                .docker
                .start_container(id, None::<StartContainerOptions>)
                .await
                .map(drop),
            ContainerAction::Stop => self
                .docker
                .stop_container(id, None::<StopContainerOptions>)
                .await
                .map(drop),
            ContainerAction::Restart => {
                self.docker
                    .restart_container(id, None::<RestartContainerOptions>)
                    .await
            }
        };
        match result {
            // 304: already in the requested state.
            Err(error) if status_code(&error) != Some(304) => Err(docker_error(error)),
            _ => Ok(()),
        }
    }
}

#[async_trait]
impl ContainerStreams for DockerEngine {
    async fn logs(&self, id: &str) -> Result<BoxStream<'static, Result<String>>> {
        self.require_container(id).await?;
        let options = LogsOptionsBuilder::new()
            .follow(true)
            .stdout(true)
            .stderr(true)
            .tail(LOG_TAIL)
            .build();
        Ok(self
            .docker
            .logs(id, Some(options))
            .map(|chunk| {
                chunk
                    .map(|c| String::from_utf8_lossy(&c.into_bytes()).into_owned())
                    .map_err(docker_error)
            })
            .boxed())
    }

    async fn stats(&self, id: &str) -> Result<BoxStream<'static, Result<StatsSample>>> {
        self.require_container(id).await?;
        let options = StatsOptionsBuilder::new().stream(true).build();
        Ok(self
            .docker
            .stats(id, Some(options))
            .map(|stats| stats.map(|s| stats_sample(&s)).map_err(docker_error))
            .boxed())
    }
}
