use std::sync::Arc;

use chrono::{DateTime, Utc};
use git_compose_domain::changes::affected_services;
use git_compose_domain::deploy::Trigger;
use tokio::sync::{Mutex, RwLock};

use crate::deploy::Deployer;
use crate::error::Result;
use crate::ports::*;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyncStatus {
    /// Whether the last sync succeeded.
    pub is_running: bool,
    pub last_sync: Option<DateTime<Utc>>,
    pub commit: Option<Commit>,
}

pub struct Synchronizer {
    git: Arc<dyn GitRepository>,
    catalog: Arc<dyn ServiceCatalog>,
    deployer: Arc<Deployer>,
    notifier: Arc<dyn Notifier>,
    clock: Arc<dyn Clock>,
    status: RwLock<SyncStatus>,
    running: Mutex<()>,
}

impl Synchronizer {
    pub fn new(
        git: Arc<dyn GitRepository>,
        catalog: Arc<dyn ServiceCatalog>,
        deployer: Arc<Deployer>,
        notifier: Arc<dyn Notifier>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            git,
            catalog,
            deployer,
            notifier,
            clock,
            status: RwLock::default(),
            running: Mutex::default(),
        }
    }

    pub async fn status(&self) -> SyncStatus {
        self.status.read().await.clone()
    }

    /// Pulls the repository and redeploys the services that changed.
    pub async fn run(&self) -> Result<()> {
        let _guard = self.running.lock().await;
        let changed = match self.pull().await {
            Ok(changed) => changed,
            Err(error) => {
                self.status.write().await.is_running = false;
                return Err(error);
            }
        };
        if !changed.is_empty() {
            self.notifier
                .success("Changes detected in git.\nSynced successfully.")
                .await;
            self.redeploy(&changed).await?;
        }
        Ok(())
    }

    async fn pull(&self) -> Result<Vec<String>> {
        let changed = if self.git.ensure_cloned().await? {
            Vec::new()
        } else {
            self.git.update().await?.changed_files
        };
        let commit = self.git.head().await?;
        *self.status.write().await = SyncStatus {
            is_running: true,
            last_sync: Some(self.clock.now()),
            commit: Some(commit),
        };
        Ok(changed)
    }

    async fn redeploy(&self, changed: &[String]) -> Result<()> {
        // Listed after the pull, so services added by it are included.
        let services = self.catalog.list().await?;
        let changed: Vec<&str> = changed.iter().map(String::as_str).collect();
        let directories: Vec<(&str, &str)> = services
            .iter()
            .map(|s| (s.name.as_str(), s.directory.as_str()))
            .collect();
        for name in affected_services(&changed, &directories) {
            if let Err(error) = self.deployer.deploy_as(name, Trigger::Sync).await {
                tracing::error!(service = name, %error, "deploy failed");
            }
        }
        Ok(())
    }
}
