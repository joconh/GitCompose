use std::sync::Arc;

use git_compose_domain::backup::BackupName;
use git_compose_domain::migration::{is_enabled, volume_path};

use crate::error::{Error, Result};
use crate::migrate::DataDirectory;
use crate::ports::*;
use crate::{find_service, project_name};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Backup {
    pub name: String,
    pub size: String,
    pub date: String,
}

/// The data directories that migrations leave behind.
pub struct Backups {
    catalog: Arc<dyn ServiceCatalog>,
    containers: Arc<dyn ContainerQuery>,
    directories: Arc<dyn HostDirectories>,
}

impl Backups {
    pub fn new(
        catalog: Arc<dyn ServiceCatalog>,
        containers: Arc<dyn ContainerQuery>,
        directories: Arc<dyn HostDirectories>,
    ) -> Self {
        Self {
            catalog,
            containers,
            directories,
        }
    }

    /// Host data directory of the migratable container, else of the first one.
    async fn data_directory(&self, service: &str) -> Result<Option<DataDirectory>> {
        let service = find_service(self.catalog.as_ref(), service).await?;
        let containers = self
            .containers
            .in_project(&project_name(&service.name))
            .await?;
        let Some(container) = containers
            .iter()
            .find(|c| is_enabled(&c.labels))
            .or_else(|| containers.first())
        else {
            return Ok(None);
        };
        let volume = volume_path(&container.labels);
        Ok(container
            .mounts
            .iter()
            .find(|m| {
                m.destination
                    .strip_prefix(volume)
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
            })
            .and_then(|m| DataDirectory::parse(&m.source)))
    }

    /// Newest first.
    pub async fn list(&self, service: &str) -> Result<Vec<Backup>> {
        let Some(data) = self.data_directory(service).await? else {
            return Ok(Vec::new());
        };
        let mut backups: Vec<(BackupName, String)> = self
            .directories
            .list(&data.parent)
            .await?
            .into_iter()
            .filter_map(|entry| Some((BackupName::parse(&entry.name)?, entry.size)))
            .filter(|(name, _)| name.belongs_to(&data.name))
            .collect();
        backups.sort_by(|a, b| b.0.cmp(&a.0));
        Ok(backups
            .into_iter()
            .map(|(name, size)| Backup {
                date: name.date(),
                name: name.as_str().to_string(),
                size,
            })
            .collect())
    }

    pub async fn delete(&self, service: &str, backup: &str) -> Result<()> {
        let name = BackupName::parse(backup)
            .ok_or_else(|| Error::Invalid("Invalid backup name format".into()))?;
        let data = self
            .data_directory(service)
            .await?
            .ok_or_else(|| Error::Invalid("Could not determine volume path".into()))?;
        if !name.belongs_to(&data.name) {
            return Err(Error::Invalid(
                "Backup does not belong to this service".into(),
            ));
        }
        self.directories.remove(&data.parent, name.as_str()).await
    }
}
