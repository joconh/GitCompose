use std::sync::Arc;

use git_compose_domain::deploy::DeployRecord;
use git_compose_domain::diff::{DiffLine, diff_lines, has_changes};

use crate::error::Result;
use crate::find_service;
use crate::ports::*;

/// Deploys shown per service; the store keeps about as many.
const SHOWN: usize = 50;

/// The compose file as Git has it now against the one last deployed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComposeDiff {
    /// `None` if the service was never deployed by this agent.
    pub deployed_commit: Option<String>,
    pub lines: Vec<DiffLine>,
    pub has_changes: bool,
}

/// What was deployed, when, and how it went.
pub struct DeployLog {
    catalog: Arc<dyn ServiceCatalog>,
    history: Arc<dyn DeployHistory>,
    deployed: Arc<dyn DeployedComposes>,
}

impl DeployLog {
    pub fn new(
        catalog: Arc<dyn ServiceCatalog>,
        history: Arc<dyn DeployHistory>,
        deployed: Arc<dyn DeployedComposes>,
    ) -> Self {
        Self {
            catalog,
            history,
            deployed,
        }
    }

    /// Newest first. An unknown service is an error, not an empty list.
    pub async fn recent(&self, service: &str) -> Result<Vec<DeployRecord>> {
        let service = find_service(self.catalog.as_ref(), service).await?;
        self.history.recent(&service.name, SHOWN).await
    }

    /// Both sides are the file as written, with `<bw:item:field>` placeholders:
    /// a secret's value never enters the diff. A changed value shows up in the
    /// sync state instead, through the configuration hash.
    pub async fn diff(&self, service: &str) -> Result<ComposeDiff> {
        let service = find_service(self.catalog.as_ref(), service).await?;
        let wanted = self.catalog.read_compose(&service).await?;
        let Some(last) = self.deployed.last(&service.name).await? else {
            return Ok(ComposeDiff {
                deployed_commit: None,
                lines: Vec::new(),
                has_changes: false,
            });
        };
        let lines = diff_lines(&last.content, &wanted);
        Ok(ComposeDiff {
            deployed_commit: Some(last.commit),
            has_changes: has_changes(&lines),
            lines,
        })
    }
}
