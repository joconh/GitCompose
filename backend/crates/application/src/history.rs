use std::sync::Arc;

use git_compose_domain::deploy::DeployRecord;

use crate::error::Result;
use crate::find_service;
use crate::ports::*;

/// Deploys shown per service; the store keeps about as many.
const SHOWN: usize = 50;

/// What was deployed, when, and how it went.
pub struct DeployLog {
    catalog: Arc<dyn ServiceCatalog>,
    history: Arc<dyn DeployHistory>,
}

impl DeployLog {
    pub fn new(catalog: Arc<dyn ServiceCatalog>, history: Arc<dyn DeployHistory>) -> Self {
        Self { catalog, history }
    }

    /// Newest first. An unknown service is an error, not an empty list.
    pub async fn recent(&self, service: &str) -> Result<Vec<DeployRecord>> {
        let service = find_service(self.catalog.as_ref(), service).await?;
        self.history.recent(&service.name, SHOWN).await
    }
}
