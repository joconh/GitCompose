//! `docker compose up` through the CLI.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use async_trait::async_trait;
use git_compose_application::error::{Error, Result};
use git_compose_application::ports::{ComposeRun, ComposeRunner, Injection, ServiceDefinition};
use tokio::process::Command;

use crate::catalog::INJECTED_PREFIX;
use crate::external;

/// A hook that hangs would hold the service's deploy lock for ever.
const HOOK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10 * 60);

pub struct ComposeCli {
    docker: PathBuf,
}

impl ComposeCli {
    pub fn new(docker: impl Into<PathBuf>) -> Self {
        Self {
            docker: docker.into(),
        }
    }
}

/// Variables Compose and the Docker CLI need. The agent's own settings
/// (`ADMIN_TOKEN`, `BW_*`, `PORT`, ...) must not reach Compose interpolation,
/// where they would beat a service's `.env` file.
fn passes_to_compose(name: &str) -> bool {
    matches!(
        name,
        "PATH"
            | "HOME"
            | "USER"
            | "LANG"
            | "TZ"
            | "XDG_RUNTIME_DIR"
            | "TMPDIR"
            | "HTTP_PROXY"
            | "HTTPS_PROXY"
            | "NO_PROXY"
            | "http_proxy"
            | "https_proxy"
            | "no_proxy"
            | "SSL_CERT_FILE"
            | "SSL_CERT_DIR"
    ) || name.starts_with("DOCKER_")
        || name.starts_with("COMPOSE_")
        || name.starts_with("LC_")
}

fn restrict_environment(command: &mut Command) {
    command.env_clear();
    for (name, value) in std::env::vars_os() {
        if name.to_str().is_some_and(passes_to_compose) {
            command.env(name, value);
        }
    }
}

/// A file only the owner can read, removed when dropped. It holds no secrets,
/// but the same care costs nothing.
struct PrivateFile(PathBuf);

impl PrivateFile {
    fn create(path: PathBuf, content: &str) -> std::io::Result<Self> {
        // A leftover could have looser permissions.
        let _ = fs::remove_file(&path);
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)?;
        let guard = Self(path);
        file.write_all(content.as_bytes())?;
        Ok(guard)
    }
}

impl Drop for PrivateFile {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_file(&self.0) {
            tracing::error!(path = %self.0.display(), %error, "could not remove secrets file");
        }
    }
}

/// Unique per call: status checks and deploys of one service may overlap.
fn injected_name() -> String {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("{INJECTED_PREFIX}-{}-{n}.yml", std::process::id())
}

/// The compose file to run against, and the directory to run in.
struct Prepared {
    directory: PathBuf,
    original: PathBuf,
    /// Removed when dropped, so it must outlive the command.
    rewritten: Option<PrivateFile>,
}

impl Prepared {
    fn new(service: &ServiceDefinition, injection: Option<&Injection>) -> Result<Self> {
        let original = PathBuf::from(&service.compose_path);
        let directory = original
            .parent()
            .ok_or_else(|| Error::Invalid("Compose file has no directory".into()))?
            .to_path_buf();
        let rewritten = injection
            .map(|i| PrivateFile::create(directory.join(injected_name()), &i.content))
            .transpose()
            .map_err(external)?;
        Ok(Self {
            directory,
            original,
            rewritten,
        })
    }

    fn file(&self) -> &Path {
        self.rewritten.as_ref().map_or(&self.original, |f| &f.0)
    }
}

impl ComposeCli {
    fn command(
        &self,
        prepared: &Prepared,
        injection: Option<&Injection>,
        args: &[&str],
    ) -> Command {
        let mut command = Command::new(&self.docker);
        restrict_environment(&mut command);
        command
            .args(["compose", "-f"])
            .arg(prepared.file())
            .args(args)
            .current_dir(&prepared.directory)
            .stdin(Stdio::null())
            .kill_on_drop(true);
        // Only this process sees the secrets, and never as part of the file.
        for (name, value) in injection.iter().flat_map(|i| &i.variables) {
            command.env(name, value);
        }
        command
    }
}

#[async_trait]
impl ComposeRunner for ComposeCli {
    async fn up(
        &self,
        service: &ServiceDefinition,
        injection: Option<Injection>,
        force_recreate: bool,
    ) -> Result<ComposeRun> {
        let prepared = Prepared::new(service, injection.as_ref())?;
        let mut args = vec!["up", "-d", "--remove-orphans"];
        if force_recreate {
            args.push("--force-recreate");
        }
        let output = self
            .command(&prepared, injection.as_ref(), &args)
            .output()
            .await
            .map_err(external)?;
        // Compose reports progress on stderr, so both streams matter.
        let printed = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let failure = (!output.status.success())
            .then(|| format!("docker compose failed ({})", output.status));
        if failure.is_some() {
            // The output is kept by the caller, after scrubbing; it is not
            // part of the message, which is sent out.
            tracing::error!(service = %service.name, "docker compose failed");
        }
        Ok(ComposeRun {
            output: printed,
            failure,
        })
    }

    async fn run_hook(
        &self,
        service: &ServiceDefinition,
        injection: Option<Injection>,
        target: &str,
        command: &[String],
    ) -> Result<ComposeRun> {
        let prepared = Prepared::new(service, injection.as_ref())?;
        let mut args = vec!["run", "--rm", "--no-deps", "-T", target];
        args.extend(command.iter().map(String::as_str));
        let output = tokio::time::timeout(
            HOOK_TIMEOUT,
            self.command(&prepared, injection.as_ref(), &args).output(),
        )
        .await;
        let output = match output {
            Ok(output) => output.map_err(external)?,
            // The command is killed when the future is dropped.
            Err(_) => {
                return Ok(ComposeRun {
                    output: String::new(),
                    failure: Some(format!(
                        "the hook took longer than {} minutes",
                        HOOK_TIMEOUT.as_secs() / 60
                    )),
                });
            }
        };
        let printed = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let failure = (!output.status.success())
            .then(|| format!("docker compose run failed ({})", output.status));
        Ok(ComposeRun {
            output: printed,
            failure,
        })
    }

    async fn down(&self, project: &str) -> Result<ComposeRun> {
        // No `-v`: volumes are never removed.
        let mut command = Command::new(&self.docker);
        restrict_environment(&mut command);
        let output = command
            .args(["compose", "-p", project, "down", "--remove-orphans"])
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output()
            .await
            .map_err(external)?;
        let printed = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let failure = (!output.status.success())
            .then(|| format!("docker compose down failed ({})", output.status));
        Ok(ComposeRun {
            output: printed,
            failure,
        })
    }

    async fn config_hashes(
        &self,
        service: &ServiceDefinition,
        injection: Option<Injection>,
    ) -> Result<BTreeMap<String, String>> {
        let prepared = Prepared::new(service, injection.as_ref())?;
        let output = self
            .command(&prepared, injection.as_ref(), &["config", "--hash", "*"])
            .output()
            .await
            .map_err(external)?;
        if !output.status.success() {
            // stderr can echo the configuration, so it stays out of the error.
            tracing::error!(service = %service.name, "docker compose config failed");
            return Err(Error::External(format!(
                "docker compose config failed ({})",
                output.status
            )));
        }
        // One `<service> <hash>` per line; warnings are on stderr.
        Ok(String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter_map(|line| line.split_once(' '))
            .map(|(name, hash)| (name.to_string(), hash.trim().to_string()))
            .collect())
    }
}
