use std::sync::Arc;

use git_compose_domain::deploy::Outcome;

use crate::deploy::Deployer;
use crate::error::{Error, Result};
use crate::find_service;
use crate::ports::*;

/// How many past deploys a rollback may pick from.
const LOOKBACK: usize = 50;

/// Deploys the files of an earlier commit and holds the service there, and
/// lets it go again.
pub struct Rollbacks {
    git: Arc<dyn GitRepository>,
    catalog: Arc<dyn ServiceCatalog>,
    history: Arc<dyn DeployHistory>,
    pauses: Arc<dyn Pauses>,
    deployer: Arc<Deployer>,
    clock: Arc<dyn Clock>,
    /// Where the old files are laid out, one directory per service.
    snapshots: String,
}

impl Rollbacks {
    pub fn new(
        git: Arc<dyn GitRepository>,
        catalog: Arc<dyn ServiceCatalog>,
        history: Arc<dyn DeployHistory>,
        pauses: Arc<dyn Pauses>,
        deployer: Arc<Deployer>,
        clock: Arc<dyn Clock>,
        snapshots: impl Into<String>,
    ) -> Self {
        Self {
            git,
            catalog,
            history,
            pauses,
            deployer,
            clock,
            snapshots: snapshots.into(),
        }
    }

    /// Only a commit this service was successfully deployed at can be chosen.
    /// The service is paused before the deploy, so that nothing deploys what
    /// Git has now on top of it, and stays paused if the deploy fails.
    pub async fn rollback(&self, name: &str, commit: &str) -> Result<()> {
        let service = find_service(self.catalog.as_ref(), name).await?;
        let deployed = self
            .history
            .recent(name, LOOKBACK)
            .await?
            .iter()
            .any(|r| r.outcome == Outcome::Succeeded && r.commit == commit);
        if !deployed {
            return Err(Error::Invalid(format!(
                "{name} was not deployed successfully at that commit"
            )));
        }
        let dest = format!("{}/{}", self.snapshots.trim_end_matches('/'), service.name);
        self.git.export(commit, &service.directory, &dest).await?;
        let file = service.compose_path.rsplit('/').next().unwrap_or_default();
        let snapshot = ServiceDefinition {
            compose_path: format!("{dest}/{file}"),
            ..service
        };
        // Only Git-tracked files are exported. A service that mounts a
        // directory or reads a file Git does not have would run empty.
        let missing = self
            .catalog
            .missing_local_files(&snapshot.compose_path)
            .await?;
        if !missing.is_empty() {
            return Err(Error::Invalid(format!(
                "{name} cannot be rolled back: it uses {} from its directory, which Git does not have at that commit",
                missing.join(", ")
            )));
        }
        self.pauses
            .pause(&Pause {
                service: name.into(),
                commit: commit.into(),
                since: self.clock.now(),
            })
            .await?;
        self.deployer.deploy_snapshot(snapshot, commit).await
    }

    /// Ends the pause and deploys what Git has now.
    pub async fn resume(&self, name: &str) -> Result<()> {
        find_service(self.catalog.as_ref(), name).await?;
        self.pauses.resume(name).await?;
        self.deployer.deploy(name).await
    }
}
