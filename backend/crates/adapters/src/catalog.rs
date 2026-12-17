//! Services are directories of the work tree holding a `docker-compose.yml`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use async_trait::async_trait;
use git_compose_application::error::{Error, Result};
use git_compose_application::ports::{ServiceCatalog, ServiceDefinition};
use git_compose_domain::files::is_viewable;
use git_compose_domain::policy::{LABEL_SYNC, SyncPolicy};

use crate::{blocking, external};

pub(crate) const COMPOSE_FILE: &str = "docker-compose.yml";
/// Holds injected secrets while compose runs.
pub(crate) const INJECTED_FILE: &str = "docker-compose-tmp.yml";

pub struct FileCatalog {
    root: PathBuf,
}

impl FileCatalog {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }
}

/// Visits every file below `dir`, skipping hidden directories. Symlinked
/// directories are not followed.
fn walk(dir: &Path, visit: &mut impl FnMut(&Path, &str, bool)) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        if kind.is_dir() {
            if !name.starts_with('.') {
                walk(&entry.path(), visit);
            }
        } else {
            visit(&entry.path(), &name, kind.is_symlink());
        }
    }
}

fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .into_owned()
}

fn list_services(root: &Path) -> Vec<ServiceDefinition> {
    let mut services = Vec::new();
    walk(root, &mut |path, name, _| {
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
    services.sort_by(|a, b| (&a.name, &a.directory).cmp(&(&b.name, &b.directory)));
    services
}

fn viewable_files(directory: &Path) -> BTreeMap<String, String> {
    let mut files = BTreeMap::new();
    walk(directory, &mut |path, name, is_symlink| {
        // A symlink could point anywhere on the agent's filesystem.
        if is_symlink || name == INJECTED_FILE || !is_viewable(name) {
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

/// Labels are a map (`key: value`) or a list (`key=value`) in Compose.
fn policy_of(document: &serde_norway::Value) -> SyncPolicy {
    let services = document.get("services").and_then(|s| s.as_mapping());
    let values: Vec<String> = services
        .into_iter()
        .flat_map(|services| services.values())
        .filter_map(|service| service.get("labels"))
        .filter_map(|labels| match labels {
            serde_norway::Value::Mapping(map) => map
                .get(LABEL_SYNC)
                .map(|v| v.as_str().map_or_else(|| format!("{v:?}"), str::to_string)),
            serde_norway::Value::Sequence(items) => items
                .iter()
                .filter_map(|item| item.as_str()?.strip_prefix(LABEL_SYNC)?.strip_prefix('='))
                .map(str::to_string)
                .next(),
            _ => None,
        })
        .collect();
    SyncPolicy::from_values(values.iter().map(String::as_str))
}

#[async_trait]
impl ServiceCatalog for FileCatalog {
    async fn list(&self) -> Result<Vec<ServiceDefinition>> {
        let root = self.root.clone();
        blocking(move || Ok(list_services(&root))).await
    }

    async fn read_compose(&self, service: &ServiceDefinition) -> Result<String> {
        let path = service.compose_path.clone();
        blocking(move || read(&path)).await
    }

    async fn image_of(&self, service: &ServiceDefinition, key: &str) -> Result<Option<String>> {
        let content = self.read_compose(service).await?;
        let document: serde_norway::Value = serde_norway::from_str(&content)
            .map_err(|e| Error::Invalid(format!("Invalid compose file: {e}")))?;
        Ok(document
            .get("services")
            .and_then(|services| services.get(key))
            .and_then(|service| service.get("image"))
            .and_then(|image| image.as_str())
            .map(str::to_string))
    }

    async fn sync_policy(&self, service: &ServiceDefinition) -> Result<SyncPolicy> {
        let content = self.read_compose(service).await?;
        let document: serde_norway::Value = serde_norway::from_str(&content)
            .map_err(|e| Error::Invalid(format!("Invalid compose file: {e}")))?;
        Ok(policy_of(&document))
    }

    async fn read_files(&self, service: &ServiceDefinition) -> Result<BTreeMap<String, String>> {
        let directory = self.root.join(&service.directory);
        blocking(move || Ok(viewable_files(&directory))).await
    }
}
