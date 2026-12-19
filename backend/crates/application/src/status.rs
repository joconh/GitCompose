use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::{DateTime, Utc};
use git_compose_domain::deploy::{Outcome, needs_recreate};
use git_compose_domain::flags::{config_changed, secrets_changed};
use git_compose_domain::policy::SyncPolicy;
use git_compose_domain::service::{
    COMPLETED, Observed, SyncEvidence, SyncState, is_completed, sync_state,
};

use crate::deploy::Deployer;
use crate::error::Result;
use crate::ports::*;
use crate::project_name;

/// How long the hashes Git asks for are trusted. They change with the commit,
/// which is part of the key, or with a secret, which is only noticed after this.
const HASHES_VALID_FOR: Duration = Duration::from_secs(5 * 60);

/// How many deploys back to look for the last successful one.
const LOOKBACK: usize = 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceSync {
    pub name: String,
    pub state: SyncState,
    pub policy: SyncPolicy,
    /// The commit it is paused at after a rollback.
    pub paused: Option<String>,
    /// The configuration differs although nothing in Git changed: most likely
    /// a secret in the vault.
    pub secrets_changed: bool,
}

struct Remembered {
    commit: String,
    at: DateTime<Utc>,
    hashes: BTreeMap<String, String>,
}

/// Where each service stands against Git.
pub struct SyncStatuses {
    catalog: Arc<dyn ServiceCatalog>,
    containers: Arc<dyn ContainerQuery>,
    git: Arc<dyn GitRepository>,
    history: Arc<dyn DeployHistory>,
    retries: Arc<dyn RetryQueue>,
    pauses: Arc<dyn Pauses>,
    deployed: Arc<dyn DeployedComposes>,
    deployer: Arc<Deployer>,
    clock: Arc<dyn Clock>,
    /// `docker compose config` and the vault are slow, so the answer is kept.
    hashes: Mutex<HashMap<String, Remembered>>,
}

impl SyncStatuses {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        catalog: Arc<dyn ServiceCatalog>,
        containers: Arc<dyn ContainerQuery>,
        git: Arc<dyn GitRepository>,
        history: Arc<dyn DeployHistory>,
        retries: Arc<dyn RetryQueue>,
        pauses: Arc<dyn Pauses>,
        deployed: Arc<dyn DeployedComposes>,
        deployer: Arc<Deployer>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            catalog,
            containers,
            git,
            history,
            retries,
            pauses,
            deployed,
            deployer,
            clock,
            hashes: Mutex::default(),
        }
    }

    pub async fn all(&self) -> Result<Vec<ServiceSync>> {
        let services = self.catalog.list().await?;
        // Before the first clone there is no commit, and no service either.
        // If the commit cannot be read with services present, none can be judged.
        let head = if services.is_empty() {
            None
        } else {
            match self.git.head().await {
                Ok(commit) => Some(commit.hash),
                Err(error) => {
                    tracing::warn!(%error, "cannot read the current commit");
                    None
                }
            }
        };
        let mut statuses = Vec::new();
        for service in services {
            let (state, secrets_changed) = match &head {
                None => (SyncState::Unknown, false),
                Some(head) => match self.state_of(&service, head).await {
                    Ok(judged) => judged,
                    Err(error) => {
                        tracing::warn!(service = %service.name, %error, "cannot work out the sync state");
                        (SyncState::Unknown, false)
                    }
                },
            };
            let policy = self
                .catalog
                .options(&service)
                .await
                .unwrap_or_default()
                .sync;
            let paused = match self.pauses.get(&service.name).await {
                Ok(pause) => pause.map(|p| p.commit),
                Err(error) => {
                    tracing::warn!(service = %service.name, %error, "cannot read the pause");
                    None
                }
            };
            statuses.push(ServiceSync {
                name: service.name,
                state,
                policy,
                paused,
                secrets_changed,
            });
        }
        Ok(statuses)
    }

    /// The state, and whether a changed secret is the likely cause of drift.
    async fn state_of(&self, service: &ServiceDefinition, head: &str) -> Result<(SyncState, bool)> {
        let name = service.name.as_str();
        let recent = self.history.recent(name, LOOKBACK).await?;
        // A retry without failures is a deploy that is owed, not one that failed.
        let failing = self
            .retries
            .get(name)
            .await?
            .is_some_and(|r| r.failures > 0)
            || recent.first().is_some_and(|r| r.outcome == Outcome::Failed);
        let deploying = self.deployer.is_deploying(name);
        // Not worth the Compose call: these outrank anything it could add.
        if failing || deploying {
            let state = sync_state(&SyncEvidence {
                failing,
                deploying,
                wanted: &BTreeMap::new(),
                containers: &[],
                files_changed: false,
            });
            return Ok((state, false));
        }

        let deployed_at = recent.first().map(|r| r.finished_at);
        let wanted = self.wanted(service, head, deployed_at).await?;
        let containers = self.containers.in_project(&project_name(name)).await?;
        // Their stored hash holds a container id that Git cannot know: take
        // the hash as matching and judge only whether they run.
        let shared = self
            .catalog
            .options(service)
            .await
            .unwrap_or_default()
            .shares_network;
        let observed: Vec<Observed> = containers
            .iter()
            .filter_map(|c| {
                let service_name = c.labels.get("com.docker.compose.service")?;
                Some(Observed {
                    service: service_name,
                    state: if is_completed(&c.snapshot.state, c.snapshot.exit_code) {
                        COMPLETED
                    } else {
                        &c.snapshot.state
                    },
                    hash: if shared.iter().any(|s| s == service_name) {
                        wanted.get(service_name).map(String::as_str)
                    } else {
                        c.labels
                            .get("com.docker.compose.config-hash")
                            .map(String::as_str)
                    },
                })
            })
            .collect();
        let last_good = recent.iter().find(|r| r.outcome == Outcome::Succeeded);
        let files_changed = match last_good {
            Some(good) if good.commit != head => {
                self.files_changed(service, &good.commit, head).await
            }
            _ => false,
        };
        let state = sync_state(&SyncEvidence {
            failing,
            deploying,
            wanted: &wanted,
            containers: &observed,
            files_changed,
        });
        let changed = config_changed(&wanted, &observed);
        let unchanged = changed && self.compose_unchanged(service).await;
        Ok((state, secrets_changed(changed, unchanged, files_changed)))
    }

    /// The compose file in Git is the one that was last deployed.
    async fn compose_unchanged(&self, service: &ServiceDefinition) -> bool {
        let deployed = self.deployed.last(&service.name).await.ok().flatten();
        let current = self.catalog.read_compose(service).await.ok();
        matches!((deployed, current), (Some(deployed), Some(current)) if deployed.content == current)
    }

    async fn wanted(
        &self,
        service: &ServiceDefinition,
        head: &str,
        deployed_at: Option<chrono::DateTime<chrono::Utc>>,
    ) -> Result<BTreeMap<String, String>> {
        let now = self.clock.now();
        // A deploy after the hashes were read may have changed them (a secret).
        let fresh = |r: &Remembered| {
            r.commit == head
                && deployed_at.is_none_or(|d| d <= r.at)
                && (now - r.at)
                    .to_std()
                    .is_ok_and(|age| age < HASHES_VALID_FOR)
        };
        if let Some(r) = self
            .hashes
            .lock()
            .expect("hash cache poisoned")
            .get(&service.name)
            .filter(|r| fresh(r))
        {
            return Ok(r.hashes.clone());
        }
        let hashes = self.deployer.config_hashes(service).await?;
        self.hashes.lock().expect("hash cache poisoned").insert(
            service.name.clone(),
            Remembered {
                commit: head.into(),
                at: now,
                hashes: hashes.clone(),
            },
        );
        Ok(hashes)
    }

    /// A commit that cannot be compared, for example one that is gone after a
    /// force push, counts as no change: the hashes still tell the rest.
    async fn files_changed(&self, service: &ServiceDefinition, from: &str, to: &str) -> bool {
        match self.git.changed_between(from, to).await {
            Ok(changed) => {
                let changed: Vec<&str> = changed.iter().map(String::as_str).collect();
                let compose_file = service.compose_path.rsplit('/').next().unwrap_or_default();
                needs_recreate(&changed, &service.directory, compose_file)
            }
            Err(error) => {
                tracing::warn!(service = %service.name, %error, "cannot compare commits");
                false
            }
        }
    }
}
