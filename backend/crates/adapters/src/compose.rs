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

use std::time::Duration;

/// A command that hangs would hold the service's deploy lock, and with it the
/// poll loop and the shutdown, for ever. `up` may pull large images.
const UP_TIMEOUT: Duration = Duration::from_secs(30 * 60);
const HOOK_TIMEOUT: Duration = Duration::from_secs(10 * 60);
const DOWN_TIMEOUT: Duration = Duration::from_secs(10 * 60);
const CONFIG_TIMEOUT: Duration = Duration::from_secs(2 * 60);

pub struct ComposeCli {
    docker: PathBuf,
    /// Replaces every limit above; for tests.
    limit: Option<Duration>,
}

impl ComposeCli {
    pub fn new(docker: impl Into<PathBuf>) -> Self {
        Self {
            docker: docker.into(),
            limit: None,
        }
    }

    pub fn with_timeout(mut self, limit: Duration) -> Self {
        self.limit = Some(limit);
        self
    }

    /// Runs `command`; `None` if it took longer than the limit, in which case
    /// it has been killed.
    async fn within(
        &self,
        mut command: Command,
        default: Duration,
    ) -> std::io::Result<Option<std::process::Output>> {
        let limit = self.limit.unwrap_or(default);
        match tokio::time::timeout(limit, command.output()).await {
            Ok(output) => output.map(Some),
            // The command is killed when the future is dropped.
            Err(_) => Ok(None),
        }
    }
}

fn took_too_long(limit: Duration) -> String {
    if limit.as_secs() >= 60 {
        format!("took longer than {} minutes", limit.as_secs() / 60)
    } else {
        format!("took longer than {} seconds", limit.as_secs().max(1))
    }
}

fn timed_out(what: &str, limit: Duration) -> ComposeRun {
    ComposeRun {
        output: String::new(),
        failure: Some(format!("{what} {}", took_too_long(limit))),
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
        let command = self.command(&prepared, injection.as_ref(), &args);
        let Some(output) = self.within(command, UP_TIMEOUT).await.map_err(external)? else {
            tracing::error!(service = %service.name, "docker compose up timed out");
            return Ok(timed_out(
                "docker compose up",
                self.limit.unwrap_or(UP_TIMEOUT),
            ));
        };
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
        let command = self.command(&prepared, injection.as_ref(), &args);
        let Some(output) = self.within(command, HOOK_TIMEOUT).await.map_err(external)? else {
            return Ok(timed_out("the hook", self.limit.unwrap_or(HOOK_TIMEOUT)));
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
        command
            .args(["compose", "-p", project, "down", "--remove-orphans"])
            .stdin(Stdio::null())
            .kill_on_drop(true);
        let Some(output) = self.within(command, DOWN_TIMEOUT).await.map_err(external)? else {
            return Ok(timed_out(
                "docker compose down",
                self.limit.unwrap_or(DOWN_TIMEOUT),
            ));
        };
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
        let command = self.command(&prepared, injection.as_ref(), &["config", "--hash", "*"]);
        let Some(output) = self
            .within(command, CONFIG_TIMEOUT)
            .await
            .map_err(external)?
        else {
            return Err(Error::External(format!(
                "docker compose config {}",
                took_too_long(self.limit.unwrap_or(CONFIG_TIMEOUT))
            )));
        };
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
