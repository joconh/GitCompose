//! Runs the commands of custom actions with `sh -c`.

use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use async_trait::async_trait;
use git_compose_application::error::Result;
use git_compose_application::ports::{CommandRunner, ComposeRun};
use tokio::process::Command;

use crate::external;

/// A command that hangs would hold the service's actions for ever.
const TIMEOUT: Duration = Duration::from_secs(10 * 60);

pub struct ShellRunner {
    root: PathBuf,
    timeout: Duration,
}

impl ShellRunner {
    /// `root` is the work tree: directories given to `run` are below it.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            timeout: TIMEOUT,
        }
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }
}

#[async_trait]
impl CommandRunner for ShellRunner {
    async fn run(&self, directory: &str, command: &str) -> Result<ComposeRun> {
        let mut shell = Command::new("sh");
        shell
            .arg("-c")
            .arg(command)
            .current_dir(self.root.join(directory))
            .stdin(Stdio::null())
            .kill_on_drop(true);
        let output = match tokio::time::timeout(self.timeout, shell.output()).await {
            Ok(output) => output.map_err(external)?,
            // The command is killed when the future is dropped.
            Err(_) => {
                return Ok(ComposeRun {
                    output: String::new(),
                    failure: Some(format!(
                        "the command took longer than {}",
                        describe(self.timeout)
                    )),
                });
            }
        };
        let printed = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let failure =
            (!output.status.success()).then(|| format!("the command failed ({})", output.status));
        Ok(ComposeRun {
            output: printed,
            failure,
        })
    }
}

fn describe(timeout: Duration) -> String {
    if timeout.as_secs() >= 60 {
        format!("{} minutes", timeout.as_secs() / 60)
    } else {
        format!("{} seconds", timeout.as_secs())
    }
}
