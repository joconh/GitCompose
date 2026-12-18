//! Use cases and the ports they depend on.

pub mod error;
pub mod ports;

mod actions;
mod backups;
mod deploy;
mod heal;
mod history;
mod images;
mod inspect;
mod migrate;
mod operate;
mod prune;
mod rollback;
mod status;
mod sync;

pub use actions::ActionRunner;
pub use backups::{Backup, Backups};
pub use deploy::{DeployDeps, Deployer};
pub use heal::Healer;
pub use history::{ComposeDiff, DeployLog};
pub use images::{ImageUpdates, ServiceUpdate};
pub use inspect::{ContainerView, Inspector, SecretAudit, ServiceView};
pub use migrate::{DatabaseDriver, MigrationDeps, MigrationPlan, Migrator, PostgresDriver};
pub use operate::ContainerOperator;
pub use prune::Pruner;
pub use rollback::Rollbacks;
pub use status::{ServiceSync, SyncStatuses};
pub use sync::{SyncStatus, Synchronizer};

use ports::{ServiceCatalog, ServiceDefinition};

/// Compose names a project after its directory, lowercased.
fn project_name(service: &str) -> String {
    service.to_lowercase()
}

async fn find_service(
    catalog: &dyn ServiceCatalog,
    name: &str,
) -> error::Result<ServiceDefinition> {
    catalog
        .list()
        .await?
        .into_iter()
        .find(|s| s.name == name)
        .ok_or_else(|| error::Error::NotFound(format!("Service {name}")))
}
