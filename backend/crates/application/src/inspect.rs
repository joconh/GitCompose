use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use chrono::{DateTime, Utc};
use git_compose_domain::container::{display_status, display_uptime};
use git_compose_domain::migration::is_enabled;
use git_compose_domain::secrets::{Placeholder, find_placeholders, references};
use git_compose_domain::service::{ServiceState, aggregate};

use crate::error::Result;
use crate::ports::*;
use crate::{find_service, project_name};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceView {
    pub name: String,
    pub state: ServiceState,
    pub last_started: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContainerView {
    pub id: String,
    pub name: String,
    pub status: String,
    pub state: String,
    pub uptime: String,
    pub image: String,
    pub created: String,
    pub ports: String,
    pub migration_enabled: bool,
}

/// Whether a placeholder can be resolved. Never carries the secret itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretAudit {
    pub placeholder: Placeholder,
    pub found: bool,
    pub error: Option<String>,
}

/// An encrypted file of a service. Never carries a value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretFileView {
    pub file: String,
    pub variables: Vec<SecretVariable>,
    /// Why the file could not be decrypted, or is not usable.
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretVariable {
    pub name: String,
    /// Whether the compose file reads it as `${NAME}`.
    pub used: bool,
}

/// Read-only views of services.
pub struct Inspector {
    catalog: Arc<dyn ServiceCatalog>,
    containers: Arc<dyn ContainerQuery>,
    secrets: Arc<dyn SecretStore>,
    files: Arc<dyn SecretFiles>,
    clock: Arc<dyn Clock>,
}

impl Inspector {
    pub fn new(
        catalog: Arc<dyn ServiceCatalog>,
        containers: Arc<dyn ContainerQuery>,
        secrets: Arc<dyn SecretStore>,
        files: Arc<dyn SecretFiles>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            catalog,
            containers,
            secrets,
            files,
            clock,
        }
    }

    pub async fn services(&self) -> Result<Vec<ServiceView>> {
        let mut views = Vec::new();
        for service in self.catalog.list().await? {
            let (state, last_started) = match self
                .containers
                .in_project(&project_name(&service.name))
                .await
            {
                Ok(containers) => {
                    let snapshots: Vec<_> = containers.into_iter().map(|c| c.snapshot).collect();
                    let summary = aggregate(&snapshots);
                    (summary.state, summary.last_started)
                }
                Err(error) => {
                    tracing::warn!(service = %service.name, %error, "cannot read containers");
                    (ServiceState::Unknown, None)
                }
            };
            views.push(ServiceView {
                name: service.name,
                state,
                last_started,
            });
        }
        Ok(views)
    }

    pub async fn containers(&self, service: &str) -> Result<Vec<ContainerView>> {
        let service = find_service(self.catalog.as_ref(), service).await?;
        let now = self.clock.now();
        let containers = self
            .containers
            .in_project(&project_name(&service.name))
            .await?;
        Ok(containers
            .into_iter()
            .map(|c| ContainerView {
                id: c.id.chars().take(12).collect(),
                status: display_status(&c.snapshot).to_string(),
                uptime: display_uptime(&c.snapshot, now),
                migration_enabled: is_enabled(&c.labels),
                state: c.snapshot.state,
                name: c.name,
                image: c.image,
                created: c.created,
                ports: c.ports.join(", "),
            })
            .collect())
    }

    pub async fn files(&self, service: &str) -> Result<BTreeMap<String, String>> {
        let service = find_service(self.catalog.as_ref(), service).await?;
        self.catalog.read_files(&service).await
    }

    pub async fn audit_secrets(&self, service: &str) -> Result<Vec<SecretAudit>> {
        let service = find_service(self.catalog.as_ref(), service).await?;
        let placeholders = find_placeholders(&self.catalog.read_compose(&service).await?);
        if placeholders.is_empty() {
            return Ok(Vec::new());
        }
        if let Err(error) = self.secrets.refresh().await {
            tracing::warn!(%error, "vault refresh failed");
        }
        let mut items = HashMap::new();
        let mut audits = Vec::new();
        for placeholder in placeholders {
            if !items.contains_key(&placeholder.item) {
                let item = self.secrets.item(&placeholder.item).await?;
                items.insert(placeholder.item.clone(), item);
            }
            let found = items[&placeholder.item]
                .as_ref()
                .is_some_and(|item| item.field(&placeholder.field).is_some());
            audits.push(SecretAudit {
                placeholder,
                found,
                error: (!found).then(|| "Item or field not found in Vault".to_string()),
            });
        }
        Ok(audits)
    }

    /// The encrypted files of a service, decrypted to check that they can be,
    /// and which of their variables the compose file reads.
    pub async fn audit_secret_files(&self, service: &str) -> Result<Vec<SecretFileView>> {
        let service = find_service(self.catalog.as_ref(), service).await?;
        let audits = self.files.audit(&service.directory).await?;
        if audits.is_empty() {
            return Ok(Vec::new());
        }
        let compose = self.catalog.read_compose(&service).await?;
        Ok(audits
            .into_iter()
            .map(|audit| SecretFileView {
                file: audit.file,
                variables: audit
                    .variables
                    .into_iter()
                    .map(|name| SecretVariable {
                        used: references(&compose, &name),
                        name,
                    })
                    .collect(),
                error: audit.error,
            })
            .collect())
    }
}
