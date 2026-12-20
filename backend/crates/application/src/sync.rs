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

/// What a sync would do with one service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Deployed; recreated if a mounted file changed.
    Deploy { recreate: bool },
    /// A directory with a compose file that is not deployed yet.
    New,
    /// Its compose file is gone. Nothing is stopped unless it asked to be pruned.
    Removed,
    /// Changed, but its sync policy is manual.
    HeldManual,
    /// Changed, but a rollback paused it.
    HeldPaused,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedService {
    pub name: String,
    pub outcome: Outcome,
    /// The changed files that concern it.
    pub files: Vec<String>,
}

/// What the next sync would do, worked out without doing it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub from: Commit,
    pub to: Commit,
    /// The upstream was rewritten: the clone would be reset to it.
    pub rewritten: bool,
    /// Services to deploy come first, in the order they would run.
    pub services: Vec<PlannedService>,
}

const COMPOSE_FILE: &str = "docker-compose.yml";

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

    /// Fetches and says what a sync would do, without changing the work tree,
    /// deploying anything or notifying. `None` if Git has nothing new.
    pub async fn preview(&self) -> Result<Option<Plan>> {
        let _guard = self.running.lock().await;
        let Some(incoming) = self.git.incoming().await? else {
            return Ok(None);
        };
        let from = self.git.head().await?;
        let services = self.catalog.list().await?;
        let paths: Vec<&str> = incoming.changes.iter().map(|(p, _)| p.as_str()).collect();
        let directories: Vec<(&str, &str)> = services
            .iter()
            .map(|s| (s.name.as_str(), s.directory.as_str()))
            .collect();
        let touching = |directory: &str| -> Vec<String> {
            paths
                .iter()
                .filter(|p| {
                    directory.is_empty()
                        || p.strip_prefix(directory)
                            .is_some_and(|rest| rest.starts_with('/'))
                })
                .map(|p| p.to_string())
                .collect()
        };
        let deleted = |path: &str| {
            incoming
                .changes
                .iter()
                .any(|(p, kind)| p == path && *kind == ChangeKind::Deleted)
        };

        let mut removed = Vec::new();
        let mut held = Vec::new();
        let mut affected = Vec::new();
        for name in affected_services(&paths, &directories) {
            let Some(service) = services.iter().find(|s| s.name == name) else {
                continue;
            };
            let file = service.compose_path.rsplit('/').next().unwrap_or_default();
            let compose = if service.directory.is_empty() {
                file.to_string()
            } else {
                format!("{}/{file}", service.directory)
            };
            if deleted(&compose) {
                removed.push(name);
                continue;
            }
            let options = self.catalog.options(service).await.unwrap_or_default();
            if options.sync == SyncPolicy::Manual {
                held.push((name, Outcome::HeldManual));
            } else if self.pauses.get(name).await?.is_some() {
                held.push((name, Outcome::HeldPaused));
            } else {
                affected.push((name, options.after));
            }
        }

        let mut planned = Vec::new();
        for name in deploy_order(&affected) {
            let service = services.iter().find(|s| s.name == name);
            let recreate = service.is_some_and(|s| {
                let file = s.compose_path.rsplit('/').next().unwrap_or_default();
                needs_recreate(&paths, &s.directory, file)
            });
            planned.push(PlannedService {
                name: name.into(),
                outcome: Outcome::Deploy { recreate },
                files: service.map(|s| touching(&s.directory)).unwrap_or_default(),
            });
        }
        for (name, outcome) in held {
            let directory = services
                .iter()
                .find(|s| s.name == name)
                .map(|s| s.directory.as_str());
            planned.push(PlannedService {
                name: name.into(),
                outcome,
                files: directory.map(touching).unwrap_or_default(),
            });
        }
        // A compose file Git adds in a directory that is not a service yet.
        for (path, kind) in &incoming.changes {
            let Some(directory) = path
                .strip_suffix(COMPOSE_FILE)
                .map(|d| d.trim_end_matches('/'))
            else {
                continue;
            };
            let known = services.iter().any(|s| s.directory == directory);
            let name = directory.rsplit('/').next().unwrap_or_default();
            if *kind == ChangeKind::Added && !known && !name.is_empty() {
                planned.push(PlannedService {
                    name: name.into(),
                    outcome: Outcome::New,
                    files: touching(directory),
                });
            }
        }
        for name in removed {
            let directory = services
                .iter()
                .find(|s| s.name == name)
                .map(|s| s.directory.as_str());
            planned.push(PlannedService {
                name: name.into(),
                outcome: Outcome::Removed,
                files: directory.map(touching).unwrap_or_default(),
            });
        }
        Ok(Some(Plan {
            from,
            to: incoming.commit,
            rewritten: incoming.rewritten,
            services: planned,
        }))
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
