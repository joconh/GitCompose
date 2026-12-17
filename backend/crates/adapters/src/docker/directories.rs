//! Host directories are reached through a short lived container that mounts
//! their parent.

use async_trait::async_trait;
use bollard::container::LogOutput;
use bollard::models::{ContainerCreateBody, HostConfig};
use bollard::query_parameters::{LogsOptionsBuilder, WaitContainerOptions};
use futures::{StreamExt, TryStreamExt};
use git_compose_application::error::{Error, Result};
use git_compose_application::ports::{
    ContainerWorkbench, DirectoryEntry, DiskSpace, HostDirectories,
};

use super::workbench::bind;
use super::{DockerEngine, docker_error};

const IMAGE: &str = "alpine:3.20";
const MOUNT: &str = "/host";

/// Refuses anything that is not a direct child of the mounted directory.
fn child(name: &str) -> Result<String> {
    if name.is_empty() || name == "." || name == ".." || name.contains('/') {
        return Err(Error::Invalid(format!("Invalid directory name: {name:?}")));
    }
    Ok(format!("{MOUNT}/{name}"))
}

impl DockerEngine {
    /// Runs `argv` (no shell) with `parent` mounted and returns its stdout.
    async fn on_host(&self, parent: &str, read_only: bool, argv: Vec<String>) -> Result<String> {
        let body = ContainerCreateBody {
            image: Some(IMAGE.into()),
            cmd: Some(argv),
            host_config: Some(HostConfig {
                mounts: Some(vec![bind(parent, MOUNT, read_only)]),
                network_mode: Some("none".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let id = self.create(None, body).await?;
        let result = self.finish(&id).await;
        self.discard(&id).await?;
        result
    }

    async fn finish(&self, id: &str) -> Result<String> {
        self.start_by_id(id).await?;
        let waited = self
            .docker
            .wait_container(id, None::<WaitContainerOptions>)
            .next()
            .await;
        let options = LogsOptionsBuilder::new().stdout(true).stderr(true).build();
        let logs: Vec<LogOutput> = self
            .docker
            .logs(id, Some(options))
            .try_collect()
            .await
            .map_err(docker_error)?;
        let (mut stdout, mut stderr) = (String::new(), String::new());
        for line in logs {
            match line {
                LogOutput::StdErr { message } => {
                    stderr.push_str(&String::from_utf8_lossy(&message))
                }
                other => stdout.push_str(&String::from_utf8_lossy(&other.into_bytes())),
            }
        }
        match waited {
            Some(Ok(response)) if response.status_code == 0 => Ok(stdout),
            _ => Err(Error::External(format!(
                "Host directory operation failed: {}",
                stderr.trim()
            ))),
        }
    }
}

fn command(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|p| p.to_string()).collect()
}

#[async_trait]
impl HostDirectories for DockerEngine {
    async fn names(&self, parent: &str) -> Result<Vec<String>> {
        let argv = command(&[
            "find",
            MOUNT,
            "-mindepth",
            "1",
            "-maxdepth",
            "1",
            "-type",
            "d",
        ]);
        let output = self.on_host(parent, true, argv).await?;
        Ok(output
            .lines()
            .filter_map(|line| line.strip_prefix("/host/"))
            .map(str::to_string)
            .collect())
    }

    async fn usage(&self, parent: &str, name: &str) -> Result<DiskSpace> {
        let path = child(name)?;
        // `du` for the data, `df` for the filesystem under it; both in KiB.
        let script =
            r#"du -sk "$1" | cut -f1; df -Pk "$1" | tail -n 1 | tr -s ' ' | cut -d' ' -f4"#;
        let argv = command(&["sh", "-c", script, "sh", &path]);
        let output = self.on_host(parent, true, argv).await?;
        let mut numbers = output.lines().map(|l| l.trim().parse::<u64>());
        match (numbers.next(), numbers.next()) {
            (Some(Ok(used_kib)), Some(Ok(free_kib))) => Ok(DiskSpace { used_kib, free_kib }),
            _ => Err(Error::External(format!(
                "Could not measure disk space: {output:?}"
            ))),
        }
    }

    /// Only backup directories are measured; `du` on live data is expensive.
    async fn list(&self, parent: &str) -> Result<Vec<DirectoryEntry>> {
        let argv = command(&[
            "find",
            MOUNT,
            "-mindepth",
            "1",
            "-maxdepth",
            "1",
            "-type",
            "d",
            "-name",
            "*_bkp_*",
            "-exec",
            "du",
            "-sh",
            "{}",
            ";",
        ]);
        let output = self.on_host(parent, true, argv).await?;
        Ok(output
            .lines()
            .filter_map(|line| {
                let (size, path) = line.split_once('\t')?;
                Some(DirectoryEntry {
                    name: path.strip_prefix("/host/")?.to_string(),
                    size: size.trim().to_string(),
                })
            })
            .collect())
    }

    async fn create_empty(&self, parent: &str, name: &str) -> Result<()> {
        let path = child(name)?;
        let argv = command(&["install", "-d", "-m", "777", &path]);
        self.on_host(parent, false, argv).await.map(drop)
    }

    async fn rename(&self, parent: &str, from: &str, to: &str) -> Result<()> {
        let (from, to) = (child(from)?, child(to)?);
        // The paths are positional parameters, never part of the script.
        let script =
            r#"if [ -e "$2" ]; then echo "$2 already exists" >&2; exit 1; fi; mv "$1" "$2""#;
        let argv = command(&["sh", "-c", script, "sh", &from, &to]);
        self.on_host(parent, false, argv).await.map(drop)
    }

    async fn remove(&self, parent: &str, name: &str) -> Result<()> {
        let path = child(name)?;
        let argv = command(&["rm", "-rf", "--", &path]);
        self.on_host(parent, false, argv).await.map(drop)
    }
}
