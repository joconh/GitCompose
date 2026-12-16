//! `docker compose up` through the CLI.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use async_trait::async_trait;
use git_compose_application::error::{Error, Result};
use git_compose_application::ports::{ComposeRunner, Injection, ServiceDefinition};
use tokio::process::Command;

use crate::catalog::INJECTED_FILE;
use crate::external;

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

#[async_trait]
impl ComposeRunner for ComposeCli {
    async fn up(&self, service: &ServiceDefinition, injection: Option<Injection>) -> Result<()> {
        let original = Path::new(&service.compose_path);
        let directory = original
            .parent()
            .ok_or_else(|| Error::Invalid("Compose file has no directory".into()))?;
        let rewritten = injection
            .as_ref()
            .map(|i| PrivateFile::create(directory.join(INJECTED_FILE), &i.content))
            .transpose()
            .map_err(external)?;
        let file = rewritten.as_ref().map_or(original, |f| f.0.as_path());

        let mut command = Command::new(&self.docker);
        command
            .args(["compose", "-f"])
            .arg(file)
            .args(["up", "-d", "--remove-orphans"])
            .current_dir(directory)
            .stdin(Stdio::null())
            .kill_on_drop(true);
        // Only this process sees the secrets, and never as part of the file.
        for (name, value) in injection.iter().flat_map(|i| &i.variables) {
            command.env(name, value);
        }
        let output = command.output().await.map_err(external)?;
        if output.status.success() {
            return Ok(());
        }
        // Logged but not returned: it may echo values, and errors are sent out.
        tracing::error!(
            service = %service.name,
            stderr = %String::from_utf8_lossy(&output.stderr),
            "docker compose failed"
        );
        Err(Error::External(format!(
            "docker compose failed ({})",
            output.status
        )))
    }
}
