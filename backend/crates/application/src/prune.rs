use std::sync::Arc;

use crate::error::Result;
use crate::ports::*;
use crate::project_name;

/// Takes down the services whose directory was deleted from Git, if they asked
/// for it. Volumes are never removed.
///
/// What was deployed is remembered, so a service is found even though its
/// compose file is gone. Each is dealt with once: it is forgotten afterwards,
/// unless taking it down failed.
pub struct Pruner {
    git: Arc<dyn GitRepository>,
    catalog: Arc<dyn ServiceCatalog>,
    compose: Arc<dyn ComposeRunner>,
    deployed: Arc<dyn DeployedComposes>,
    retries: Arc<dyn RetryQueue>,
    notifier: Arc<dyn Notifier>,
}

impl Pruner {
    pub fn new(
        git: Arc<dyn GitRepository>,
        catalog: Arc<dyn ServiceCatalog>,
        compose: Arc<dyn ComposeRunner>,
        deployed: Arc<dyn DeployedComposes>,
        retries: Arc<dyn RetryQueue>,
        notifier: Arc<dyn Notifier>,
    ) -> Self {
        Self {
            git,
            catalog,
            compose,
            deployed,
            retries,
            notifier,
        }
    }

    /// One pass. Returns the services it took down.
    pub async fn prune(&self) -> Result<Vec<String>> {
        // A work tree that cannot be read must not look like an empty one.
        self.git.head().await?;
        let present: Vec<String> = self
            .catalog
            .list()
            .await?
            .into_iter()
            .map(|s| s.name)
            .collect();
        let mut pruned = Vec::new();
        for name in self.deployed.names().await? {
            if present.contains(&name) {
                continue;
            }
            if self.handle(&name).await? {
                pruned.push(name);
            }
        }
        Ok(pruned)
    }

    /// Whether the service was taken down.
    async fn handle(&self, name: &str) -> Result<bool> {
        let asked = match self.deployed.last(name).await? {
            Some(last) => self
                .catalog
                .options_in(&last.content)
                .await
                .is_ok_and(|options| options.prune),
            None => false,
        };
        let taken_down = if asked {
            let run = self.compose.down(&project_name(name)).await;
            let failure = match run {
                Ok(run) => run.failure,
                Err(error) => Some(error.to_string()),
            };
            if let Some(failure) = failure {
                tracing::error!(service = name, %failure, "prune failed");
                self.notifier
                    .failure(&format!(
                        "{name} was removed from Git, but taking it down failed: {failure}.\nIt is tried again at the next sync."
                    ))
                    .await;
                return Ok(false);
            }
            self.notifier
                .success(&format!(
                    "{name} was removed from Git; its containers are down. Its volumes are kept."
                ))
                .await;
            true
        } else {
            self.notifier
                .success(&format!(
                    "{name} was removed from Git, but its containers still run.\nAdd `gitcompose.prune: \"true\"` to a service of its compose file to have the agent take them down."
                ))
                .await;
            false
        };
        self.retries.clear(name).await?;
        self.deployed.forget(name).await?;
        Ok(taken_down)
    }
}
