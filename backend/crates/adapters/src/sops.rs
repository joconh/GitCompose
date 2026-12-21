//! `SecretFiles` through the `sops` CLI: files named `*.sops.env` in a service
//! directory hold dotenv values encrypted with age (or any key `sops` knows).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use async_trait::async_trait;
use git_compose_application::error::{Error, Result};
use git_compose_application::ports::{SecretFileAudit, SecretFiles};
use tokio::process::Command;

use crate::blocking;

/// The ending of the files that are decrypted.
pub const SUFFIX: &str = ".sops.env";
/// Reserved for the secrets taken from the vault.
const RESERVED: &str = "GIT_COMPOSE_SECRET_";
/// What `sops` may read from the agent's environment: where the age key is.
const PASSED: [&str; 5] = [
    "PATH",
    "HOME",
    "SOPS_AGE_KEY",
    "SOPS_AGE_KEY_FILE",
    "XDG_CONFIG_HOME",
];

pub struct SopsFiles {
    root: PathBuf,
    program: PathBuf,
    timeout: Duration,
}

impl SopsFiles {
    pub fn new(root: impl Into<PathBuf>, program: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            program: program.into(),
            timeout: Duration::from_secs(30),
        }
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    async fn decrypt(&self, file: &Path) -> Result<BTreeMap<String, String>> {
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        let mut command = Command::new(&self.program);
        command.env_clear();
        for variable in PASSED {
            if let Some(value) = std::env::var_os(variable) {
                command.env(variable, value);
            }
        }
        command
            .args(["decrypt", "--input-type", "dotenv", "--output-type", "json"])
            .arg(file)
            .stdin(Stdio::null())
            .kill_on_drop(true);
        let output = match tokio::time::timeout(self.timeout, command.output()).await {
            Ok(output) => output.map_err(|error| {
                Error::External(format!("cannot run sops to decrypt {name}: {error}"))
            })?,
            Err(_) => {
                return Err(Error::External(format!(
                    "sops took too long to decrypt {name}"
                )));
            }
        };
        if !output.status.success() {
            // sops says why (no key, wrong key, not an encrypted file) and
            // never prints a value.
            let reason = String::from_utf8_lossy(&output.stderr);
            let reason: String = reason.trim().chars().take(300).collect();
            return Err(Error::Invalid(format!(
                "cannot decrypt {name}: {reason} (is the age key set with SOPS_AGE_KEY or SOPS_AGE_KEY_FILE?)"
            )));
        }
        let values: BTreeMap<String, serde_json::Value> = serde_json::from_slice(&output.stdout)
            .map_err(|_| Error::Invalid(format!("{name} is not a dotenv file")))?;
        values
            .into_iter()
            .map(|(key, value)| match value {
                serde_json::Value::String(text) => Ok((key, text)),
                serde_json::Value::Number(number) => Ok((key, number.to_string())),
                serde_json::Value::Bool(flag) => Ok((key, flag.to_string())),
                _ => Err(Error::Invalid(format!("{name}: {key} is not a value"))),
            })
            .collect()
    }
}

fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !name.starts_with(RESERVED)
}

/// The encrypted files directly in `directory`, by name. Links are not
/// followed: they could point anywhere on the agent's filesystem.
fn encrypted_files(directory: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter(|entry| entry.file_name().to_string_lossy().ends_with(SUFFIX))
        .map(|entry| entry.path())
        .collect();
    files.sort();
    files
}

#[async_trait]
impl SecretFiles for SopsFiles {
    async fn variables(&self, directory: &str) -> Result<Vec<(String, String)>> {
        let directory = self.root.join(directory);
        let files = blocking(move || Ok(encrypted_files(&directory))).await?;
        let mut variables: Vec<(String, String)> = Vec::new();
        for file in files {
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            for (key, value) in self.decrypt(&file).await? {
                if !valid_name(&key) {
                    return Err(Error::Invalid(format!(
                        "{name}: `{key}` is not a usable variable name"
                    )));
                }
                if variables.iter().any(|(existing, _)| *existing == key) {
                    return Err(Error::Invalid(format!(
                        "{key} is defined by more than one encrypted file"
                    )));
                }
                variables.push((key, value));
            }
        }
        Ok(variables)
    }

    async fn audit(&self, directory: &str) -> Result<Vec<SecretFileAudit>> {
        let directory = self.root.join(directory);
        let files = blocking(move || Ok(encrypted_files(&directory))).await?;
        let mut seen: Vec<String> = Vec::new();
        let mut audits = Vec::new();
        for file in files {
            let name = file
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            // The values are dropped here: only the names go further.
            let (variables, error) = match self.decrypt(&file).await {
                Ok(values) => {
                    let mut problem = None;
                    for key in values.keys() {
                        if !valid_name(key) {
                            problem.get_or_insert(format!("`{key}` is not a usable variable name"));
                        } else if seen.contains(key) {
                            problem.get_or_insert(format!(
                                "{key} is defined by more than one encrypted file"
                            ));
                        }
                    }
                    seen.extend(values.keys().cloned());
                    (values.into_keys().collect(), problem)
                }
                Err(error) => (Vec::new(), Some(error.to_string())),
            };
            audits.push(SecretFileAudit {
                file: name,
                variables,
                error,
            });
        }
        Ok(audits)
    }
}
