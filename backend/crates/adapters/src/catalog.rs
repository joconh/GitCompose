//! Services are directories of the work tree holding a `docker-compose.yml`.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use async_trait::async_trait;
use git_compose_application::error::{Error, Result};
use git_compose_application::ports::{ServiceCatalog, ServiceDefinition};
use git_compose_domain::actions::{Action, MANIFEST, check_unique};
use git_compose_domain::files::is_viewable;
use git_compose_domain::policy::{ComposeService, ServiceOptions};

use crate::{blocking, external};

pub(crate) const COMPOSE_FILE: &str = "docker-compose.yml";
/// Holds injected secrets while compose runs.
pub(crate) const INJECTED_PREFIX: &str = "docker-compose-tmp";

pub struct FileCatalog {
    root: PathBuf,
}

impl FileCatalog {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }
}

/// Visits every file below `dir`, skipping hidden directories. Symlinked
/// directories are not followed. The first directory that cannot be read is
/// an error, after the rest has been visited.
fn walk(dir: &Path, visit: &mut impl FnMut(&Path, &str, bool)) -> std::io::Result<()> {
    let mut first_error = None;
    for entry in fs::read_dir(dir)? {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                first_error.get_or_insert(error);
                continue;
            }
        };
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        if kind.is_dir() {
            if !name.starts_with('.')
                && let Err(error) = walk(&entry.path(), visit)
            {
                first_error.get_or_insert(error);
            }
        } else {
            visit(&entry.path(), &name, kind.is_symlink());
        }
    }
    first_error.map_or(Ok(()), Err)
}

fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .into_owned()
}

/// A directory that fails to read (I/O error) is an error, not a service that
/// is gone: prune would take its containers down. A directory that is not
/// permitted is skipped: containers often own their data directories, and that
/// does not change from one pass to the next.
fn list_services(root: &Path) -> Result<Vec<ServiceDefinition>> {
    let mut services = Vec::new();
    let walked = walk(root, &mut |path, name, _| {
        let Some(dir) = path.parent() else { return };
        let Some(service) = dir.file_name() else {
            return;
        };
        if name == COMPOSE_FILE {
            services.push(ServiceDefinition {
                name: service.to_string_lossy().into_owned(),
                directory: relative(root, dir),
                compose_path: path.to_string_lossy().into_owned(),
            });
        }
    });
    match walked {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound && services.is_empty() => {}
        Err(error) => return Err(external(error)),
    }
    services.sort_by(|a, b| (&a.name, &a.directory).cmp(&(&b.name, &b.directory)));
    Ok(services)
}

fn viewable_files(directory: &Path) -> BTreeMap<String, String> {
    let mut files = BTreeMap::new();
    let _ = walk(directory, &mut |path, name, is_symlink| {
        // A symlink could point anywhere on the agent's filesystem.
        if is_symlink || name.starts_with(INJECTED_PREFIX) || !is_viewable(name) {
            return;
        }
        match fs::read_to_string(path) {
            Ok(content) => {
                files.insert(relative(directory, path), content);
            }
            Err(error) => tracing::warn!(path = %path.display(), %error, "unreadable file"),
        }
    });
    files
}

fn read(path: &str) -> Result<String> {
    fs::read_to_string(path).map_err(external)
}

/// The services of a compose file with their labels. Compose takes labels as a
/// map (`key: value`) or as a list (`key=value`).
fn services_of(document: &serde_norway::Value) -> Vec<ComposeService> {
    let scalar = |v: &serde_norway::Value| match v {
        serde_norway::Value::String(s) => Some(s.clone()),
        serde_norway::Value::Bool(b) => Some(b.to_string()),
        serde_norway::Value::Number(n) => Some(n.to_string()),
        _ => None,
    };
    document
        .get("services")
        .and_then(|s| s.as_mapping())
        .into_iter()
        .flatten()
        .filter_map(|(name, service)| {
            let labels = match service.get("labels") {
                Some(serde_norway::Value::Mapping(map)) => map
                    .iter()
                    .filter_map(|(k, v)| Some((k.as_str()?.to_string(), scalar(v)?)))
                    .collect(),
                Some(serde_norway::Value::Sequence(items)) => items
                    .iter()
                    .filter_map(|item| item.as_str()?.split_once('='))
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
                _ => HashMap::new(),
            };
            Some(ComposeService {
                name: name.as_str()?.to_string(),
                labels,
                network_mode: service
                    .get("network_mode")
                    .and_then(|m| m.as_str())
                    .map(str::to_string),
            })
        })
        .collect()
}

#[async_trait]
impl ServiceCatalog for FileCatalog {
    async fn list(&self) -> Result<Vec<ServiceDefinition>> {
        let root = self.root.clone();
        blocking(move || list_services(&root)).await
    }

    async fn read_compose(&self, service: &ServiceDefinition) -> Result<String> {
        let path = service.compose_path.clone();
        blocking(move || read(&path)).await
    }

    async fn image_of(&self, service: &ServiceDefinition, key: &str) -> Result<Option<String>> {
        let content = self.read_compose(service).await?;
        let document = parse_compose(&content)?;
        Ok(document
            .get("services")
            .and_then(|services| services.get(key))
            .and_then(|service| service.get("image"))
            .and_then(|image| image.as_str())
            .map(str::to_string))
    }

    async fn images(&self, service: &ServiceDefinition) -> Result<Vec<String>> {
        let content = self.read_compose(service).await?;
        let document = parse_compose(&content)?;
        Ok(document
            .get("services")
            .and_then(|s| s.as_mapping())
            .into_iter()
            .flat_map(|services| services.values())
            .filter_map(|service| service.get("image")?.as_str())
            .map(str::to_string)
            .collect())
    }

    async fn options_in(&self, content: &str) -> Result<ServiceOptions> {
        let document = parse_compose(content)?;
        Ok(ServiceOptions::from_services(&services_of(&document)))
    }

    async fn missing_local_files(&self, compose_path: &str) -> Result<Vec<String>> {
        let path = compose_path.to_string();
        blocking(move || {
            let document = parse_compose(&read(&path)?)?;
            let directory = Path::new(&path).parent().unwrap_or(Path::new("."));
            Ok(local_files(&document)
                .into_iter()
                .filter(|f| std::fs::symlink_metadata(directory.join(f)).is_err())
                .collect())
        })
        .await
    }

    async fn read_files(&self, service: &ServiceDefinition) -> Result<BTreeMap<String, String>> {
        let directory = self.root.join(&service.directory);
        blocking(move || Ok(viewable_files(&directory))).await
    }

    async fn read_actions(&self, service: &ServiceDefinition) -> Result<Vec<Action>> {
        let path = self.root.join(&service.directory).join(MANIFEST);
        blocking(move || {
            // A link could lead anywhere: only a file of the service counts.
            let is_file = fs::symlink_metadata(&path).is_ok_and(|m| m.is_file());
            if !is_file {
                return Ok(Vec::new());
            }
            parse_actions(&read(&path.to_string_lossy())?)
        })
        .await
    }
}

/// Parses a compose file with its `<<:` merge keys applied, as Compose reads
/// it: labels and images inherited from an anchor count.
fn parse_compose(content: &str) -> Result<serde_norway::Value> {
    let invalid = |e: serde_norway::Error| Error::Invalid(format!("Invalid compose file: {e}"));
    let mut document: serde_norway::Value = serde_norway::from_str(content).map_err(invalid)?;
    document.apply_merge().map_err(invalid)?;
    Ok(document)
}

/// Paths next to the compose file that its services need: relative bind
/// mounts and `env_file` entries. Paths with a variable in them are skipped.
fn local_files(document: &serde_norway::Value) -> Vec<String> {
    use serde_norway::Value;
    let relative = |p: &str| {
        !p.contains('$') && (p == "." || p == ".." || p.starts_with("./") || p.starts_with("../"))
    };
    let mut found = Vec::new();
    let services = document.get("services").and_then(Value::as_mapping);
    for service in services.into_iter().flatten().map(|(_, s)| s) {
        for volume in service
            .get("volumes")
            .and_then(Value::as_sequence)
            .into_iter()
            .flatten()
        {
            let source = match volume {
                Value::String(s) => s.split(':').next().map(str::to_string),
                Value::Mapping(_) if volume.get("type").and_then(Value::as_str) == Some("bind") => {
                    volume
                        .get("source")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                }
                _ => None,
            };
            found.extend(source.filter(|s| relative(s)));
        }
        let env_files: Vec<&Value> = match service.get("env_file") {
            Some(Value::Sequence(list)) => list.iter().collect(),
            Some(single @ Value::String(_)) => vec![single],
            _ => Vec::new(),
        };
        for entry in env_files {
            let optional = entry.get("required").and_then(Value::as_bool) == Some(false);
            let path = match entry {
                Value::String(s) => Some(s.as_str()),
                _ => entry.get("path").and_then(Value::as_str),
            };
            if let Some(path) = path.filter(|p| !optional && !p.contains('$')) {
                found.push(path.to_string());
            }
        }
    }
    found.sort();
    found.dedup();
    found
}

fn parse_actions(content: &str) -> Result<Vec<Action>> {
    let invalid = |reason: String| Error::Invalid(format!("Invalid {MANIFEST}: {reason}"));
    let document: serde_norway::Value =
        serde_norway::from_str(content).map_err(|e| invalid(e.to_string()))?;
    if document.is_null() {
        return Ok(Vec::new());
    }
    let entries = match document.get("actions") {
        None | Some(serde_norway::Value::Null) => return Ok(Vec::new()),
        Some(value) => value
            .as_sequence()
            .ok_or_else(|| invalid("`actions` must be a list".into()))?,
    };
    let actions = entries
        .iter()
        .map(|entry| {
            let text = |key: &str| entry.get(key).and_then(|v| v.as_str());
            let confirm = match entry.get("confirm") {
                None | Some(serde_norway::Value::Null) => false,
                Some(v) => v
                    .as_bool()
                    .ok_or_else(|| "`confirm` must be true or false".to_string())?,
            };
            Action::new(
                text("name"),
                text("icon"),
                text("color"),
                text("command"),
                confirm,
                text("description"),
            )
        })
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(invalid)?;
    check_unique(&actions).map_err(invalid)?;
    Ok(actions)
}
