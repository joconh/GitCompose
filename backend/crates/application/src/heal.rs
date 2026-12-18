use std::collections::HashSet;
use std::sync::Arc;

use git_compose_domain::deploy::Trigger;
use git_compose_domain::policy::SyncPolicy;
use git_compose_domain::service::SyncState;

use crate::deploy::Deployer;
use crate::error::Result;
use crate::ports::*;
use crate::project_name;
use crate::status::SyncStatuses;

/// Deploys again the services that asked for self-heal and drifted from Git.
///
/// A deploy that fails leaves the service `Failed`, not `OutOfSync`, so the
/// retry queue takes over and a pass does not try again.
pub struct Healer {
    statuses: Arc<SyncStatuses>,
    catalog: Arc<dyn ServiceCatalog>,
    containers: Arc<dyn ContainerQuery>,
    stops: Arc<dyn UserStops>,
    deployer: Arc<Deployer>,
    notifier: Arc<dyn Notifier>,
}

impl Healer {
    pub fn new(
        statuses: Arc<SyncStatuses>,
        catalog: Arc<dyn ServiceCatalog>,
        containers: Arc<dyn ContainerQuery>,
        stops: Arc<dyn UserStops>,
        deployer: Arc<Deployer>,
        notifier: Arc<dyn Notifier>,
    ) -> Self {
        Self {
            statuses,
            catalog,
            containers,
            stops,
            deployer,
            notifier,
        }
    }

    /// One pass over all services. Returns the names it redeployed.
    pub async fn heal(&self) -> Result<Vec<String>> {
        let stopped = self.stops.stopped().await?;
        let services = self.catalog.list().await?;
        let mut healed = Vec::new();
        for sync in self.statuses.all().await? {
            if sync.state != SyncState::OutOfSync
                || sync.policy == SyncPolicy::Manual
                || sync.paused.is_some()
            {
                continue;
            }
            let Some(service) = services.iter().find(|s| s.name == sync.name) else {
                continue;
            };
            let asked = self
                .catalog
                .options(service)
                .await
                .is_ok_and(|options| options.self_heal);
            if !asked || self.stopped_on_purpose(&sync.name, &stopped).await {
                continue;
            }
            match self.deployer.deploy_as(&sync.name, Trigger::Heal).await {
                Ok(()) => {
                    self.notifier
                        .success(&format!("{} drifted from Git; redeployed it.", sync.name))
                        .await;
                    healed.push(sync.name);
                }
                Err(error) => tracing::warn!(service = %sync.name, %error, "self-heal failed"),
            }
        }
        Ok(healed)
    }

    /// Someone stopped a container of the service and it is still down.
    async fn stopped_on_purpose(&self, service: &str, stopped: &HashSet<String>) -> bool {
        match self.containers.in_project(&project_name(service)).await {
            Ok(containers) => containers.iter().any(|c| {
                // The dashboard sends the 12-character id; Docker's own is longer.
                c.snapshot.state != "running"
                    && stopped
                        .iter()
                        .any(|id| !id.is_empty() && c.id.starts_with(id.as_str()))
            }),
            Err(error) => {
                tracing::warn!(service, %error, "cannot read containers");
                true
            }
        }
    }
}
