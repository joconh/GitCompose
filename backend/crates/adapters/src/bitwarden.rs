//! `SecretStore` through the Bitwarden CLI.

use std::path::PathBuf;
use std::process::Stdio;

use async_trait::async_trait;
use git_compose_application::error::{Error, Result};
use git_compose_application::ports::SecretStore;
use git_compose_domain::secrets::VaultItem;
use serde::Deserialize;
use tokio::process::Command;
use tokio::sync::Mutex;

use crate::external;

#[derive(Clone)]
pub struct BitwardenConfig {
    pub program: PathBuf,
    pub server: Option<String>,
    pub client_id: Option<String>,
    pub client_secret: Option<String>,
    pub password: Option<String>,
    /// An already unlocked session.
    pub session: Option<String>,
    pub insecure_tls: bool,
    pub ca_file: Option<String>,
    /// For each `bw` call: a hung one would hold the session lock and every deploy.
    pub timeout: std::time::Duration,
}

impl Default for BitwardenConfig {
    fn default() -> Self {
        Self {
            program: "bw".into(),
            server: None,
            client_id: None,
            client_secret: None,
            password: None,
            session: None,
            insecure_tls: false,
            ca_file: None,
            timeout: std::time::Duration::from_secs(120),
        }
    }
}

pub struct BitwardenCli {
    config: BitwardenConfig,
    /// Held while talking to `bw`, which keeps state on disk.
    session: Mutex<Option<String>>,
}

#[derive(Deserialize)]
struct ItemDto {
    login: Option<LoginDto>,
    #[serde(default)]
    fields: Option<Vec<FieldDto>>,
}
#[derive(Deserialize)]
struct LoginDto {
    username: Option<String>,
    password: Option<String>,
}
#[derive(Deserialize)]
struct FieldDto {
    name: Option<String>,
    value: Option<String>,
}

enum Failure {
    NotFound,
    Other(Error),
}

impl From<ItemDto> for VaultItem {
    fn from(dto: ItemDto) -> Self {
        let (username, password) = dto.login.map_or((None, None), |l| (l.username, l.password));
        Self {
            username,
            password,
            fields: dto
                .fields
                .unwrap_or_default()
                .into_iter()
                .filter_map(|f| Some((f.name?, f.value?)))
                .collect(),
        }
    }
}

impl BitwardenCli {
    pub fn new(config: BitwardenConfig) -> Self {
        let session = Mutex::new(config.session.clone());
        Self { config, session }
    }

    async fn run(
        &self,
        args: &[&str],
        session: Option<&str>,
    ) -> std::result::Result<String, Failure> {
        let mut command = Command::new(&self.config.program);
        command
            .args(args)
            .arg("--nointeraction")
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .env_remove("NODE_TLS_REJECT_UNAUTHORIZED");
        let variables = [
            ("BW_CLIENTID", self.config.client_id.as_deref()),
            ("BW_CLIENTSECRET", self.config.client_secret.as_deref()),
            ("BW_PASSWORD", self.config.password.as_deref()),
            ("BW_SESSION", session),
            ("NODE_EXTRA_CA_CERTS", self.config.ca_file.as_deref()),
            (
                "NODE_TLS_REJECT_UNAUTHORIZED",
                self.config.insecure_tls.then_some("0"),
            ),
        ];
        for (name, value) in variables {
            if let Some(value) = value {
                command.env(name, value);
            }
        }
        let output = tokio::time::timeout(self.config.timeout, command.output())
            .await
            .map_err(|_| {
                // The command is killed when the future is dropped.
                Failure::Other(external(format!(
                    "bw {} took longer than {} seconds",
                    args.first().unwrap_or(&""),
                    self.config.timeout.as_secs().max(1)
                )))
            })?
            .map_err(|e| Failure::Other(external(format!("cannot run bw: {e}"))))?;
        if output.status.success() {
            return Ok(String::from_utf8_lossy(&output.stdout).trim().to_string());
        }
        let stderr = String::from_utf8_lossy(&output.stderr);
        if stderr.trim() == "Not found." {
            return Err(Failure::NotFound);
        }
        Err(Failure::Other(external(format!(
            "bw {} failed: {}",
            args.first().unwrap_or(&""),
            stderr.trim()
        ))))
    }

    async fn unlock(&self) -> Result<String> {
        let server = self
            .config
            .server
            .as_deref()
            .ok_or_else(|| Error::Invalid("BW_HOST is not set".into()))?;
        if self.config.password.is_none() {
            return Err(Error::Invalid("BW_PASSWORD is not set".into()));
        }
        // Fails when already logged out, which is fine.
        let _ = self.run(&["logout"], None).await;
        let describe = |failure| match failure {
            Failure::NotFound => external("bw: not found"),
            Failure::Other(error) => error,
        };
        self.run(&["config", "server", server], None)
            .await
            .map_err(describe)?;
        self.run(&["login", "--apikey"], None)
            .await
            .map_err(describe)?;
        self.run(&["unlock", "--passwordenv", "BW_PASSWORD", "--raw"], None)
            .await
            .map_err(describe)
    }

    /// Runs with an unlocked vault, unlocking again if the session went stale.
    async fn unlocked(&self, args: &[&str]) -> Result<Option<String>> {
        let mut session = self.session.lock().await;
        if let Some(current) = session.as_deref() {
            match self.run(args, Some(current)).await {
                Ok(output) => return Ok(Some(output)),
                Err(Failure::NotFound) => return Ok(None),
                Err(Failure::Other(error)) => {
                    tracing::warn!(%error, "retrying with a new vault session");
                    *session = None;
                }
            }
        }
        let fresh = self.unlock().await?;
        let result = self.run(args, Some(&fresh)).await;
        *session = Some(fresh);
        match result {
            Ok(output) => Ok(Some(output)),
            Err(Failure::NotFound) => Ok(None),
            Err(Failure::Other(error)) => Err(error),
        }
    }
}

#[async_trait]
impl SecretStore for BitwardenCli {
    async fn refresh(&self) -> Result<()> {
        self.unlocked(&["sync"]).await.map(drop)
    }

    async fn item(&self, name: &str) -> Result<Option<VaultItem>> {
        if name.starts_with('-') {
            return Err(Error::Invalid(format!("Invalid vault item name: {name}")));
        }
        let Some(json) = self.unlocked(&["get", "item", name]).await? else {
            return Ok(None);
        };
        // The parse error is dropped: it could quote the secret.
        serde_json::from_str::<ItemDto>(&json)
            .map(|dto| Some(dto.into()))
            .map_err(|_| external("bw returned an unreadable item"))
    }
}
