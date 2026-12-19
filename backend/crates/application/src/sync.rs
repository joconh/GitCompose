use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use git_compose_domain::changes::affected_services;
use git_compose_domain::deploy::{Trigger, needs_recreate};
use git_compose_domain::order::deploy_order;
use git_compose_domain::policy::SyncPolicy;
use git_compose_domain::service::duplicate_names;
use tokio::sync::{Mutex, RwLock};

use crate::deploy::Deployer;
use crate::error::{Error, Result};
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
    retries: Arc<dyn RetryQueue>,
    pauses: Arc<dyn Pauses>,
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
        retries: Arc<dyn RetryQueue>,
        pauses: Arc<dyn Pauses>,
    ) -> Self {
        Self {
            git,
            catalog,
            deployer,
            notifier,
            clock,
            retries,
            pauses,
            status: RwLock::default(),
            running: Mutex::default(),
        }
    }

    pub async fn status(&self) -> SyncStatus {
        self.status.read().await.clone()
    }

    /// Pulls the repository and redeploys the services that changed.
    pub async fn run(&self) -> Result<()> {
        self.run_notifying(|| {}).await
    }

    /// Like [`run`](Self::run), calling `started` once it holds its turn, so a
    /// caller can tell a sync that is waiting from one that has begun.
    pub async fn run_notifying(&self, started: impl FnOnce()) -> Result<()> {
        let _guard = self.running.lock().await;
        started();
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

    /// Deploys again the services whose retry is due. They stay queued if the
    /// agent is shutting down.
    pub async fn retry_due(&self) -> Result<()> {
        let _guard = self.running.lock().await;
        for retry in self.retries.due(self.clock.now()).await? {
            // A deploy now would put what Git has now over the rollback.
            if self.pauses.get(&retry.service).await?.is_some() {
                self.retries.clear(&retry.service).await?;
                continue;
            }
            match self
                .deployer
                .deploy_as(&retry.service, Trigger::Retry)
                .await
            {
                // Deleted from the repository since it failed.
                Err(Error::NotFound(_)) => self.retries.clear(&retry.service).await?,
                Err(Error::Unavailable(_)) => break,
                _ => {}
            }
        }
        Ok(())
    }

    /// Time until the next retry is due: zero if one is, `None` if none waits.
    pub async fn until_next_retry(&self) -> Result<Option<Duration>> {
        let now = self.clock.now();
        Ok(self
            .retries
            .next_due()
            .await?
            .map(|due| (due - now).to_std().unwrap_or(Duration::ZERO)))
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

    /// Queues a deploy that is due now, without failures. A deploy that is
    /// already waiting for a retry keeps its place.
    async fn owe(&self, name: &str, recreate: bool) {
        let result = match self.retries.get(name).await {
            Ok(Some(pending)) if pending.recreate || !recreate => return,
            Ok(Some(pending)) => {
                self.retries
                    .schedule(&PendingRetry {
                        recreate,
                        ..pending
                    })
                    .await
            }
            Ok(None) => {
                self.retries
                    .schedule(&PendingRetry {
                        service: name.into(),
                        failures: 0,
                        due: self.clock.now(),
                        recreate,
                    })
                    .await
            }
            Err(error) => Err(error),
        };
        if let Err(error) = result {
            tracing::warn!(service = name, %error, "could not record the deploy owed");
        }
    }

    async fn redeploy(&self, changed: &[String]) -> Result<()> {
        // Listed after the pull, so services added by it are included.
        let services = self.catalog.list().await?;
        let changed: Vec<&str> = changed.iter().map(String::as_str).collect();
        let directories: Vec<(&str, &str)> = services
            .iter()
            .map(|s| (s.name.as_str(), s.directory.as_str()))
            .collect();
        for (name, directories) in duplicate_names(&directories) {
            let message = format!(
                "Several directories are named `{name}`: {}.\nThey share one Compose project; rename all but one.",
                directories.join(", ")
            );
            tracing::error!(service = name, "{message}");
            self.notifier.failure(&message).await;
        }
        let mut affected = Vec::new();
        for name in affected_services(&changed, &directories) {
            let Some(service) = services.iter().find(|s| s.name == name) else {
                continue;
            };
            // A compose file that cannot be read is left to the deploy to report.
            let options = self.catalog.options(service).await.unwrap_or_default();
            if options.sync == SyncPolicy::Manual {
                tracing::info!(service = name, "changed in Git, held back: sync is manual");
                continue;
            }
            if self.pauses.get(name).await?.is_some() {
                tracing::info!(service = name, "changed in Git, held back: paused");
                continue;
            }
            affected.push((name, options.after));
        }
        let order = deploy_order(&affected);
        // Compose does not notice a changed file that is only mounted.
        let recreates = |name: &str| {
            services.iter().find(|s| s.name == name).is_some_and(|s| {
                let compose_file = s.compose_path.rsplit('/').next().unwrap_or_default();
                needs_recreate(&changed, &s.directory, compose_file)
            })
        };
        // The pull has moved the branch: from here the diff is gone. Each
        // deploy owed is written down first, so that a crash or a shutdown
        // before it leaves it to be retried at the next start.
        for name in &order {
            self.owe(name, recreates(name)).await;
        }
        for name in order {
            let recreate = recreates(name);
            if let Err(error) = self
                .deployer
                .deploy_with(name, Trigger::Sync, recreate)
                .await
            {
                tracing::error!(service = name, %error, "deploy failed");
            }
        }
        Ok(())
    }
}
