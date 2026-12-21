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
mod users;

pub use actions::ActionRunner;
pub use backups::{Backup, Backups};
pub use deploy::{DeployDeps, Deployer};
pub use heal::Healer;
pub use history::{ComposeDiff, DeployLog};
pub use images::{ImageUpdates, ServiceUpdate};
pub use inspect::{
    ContainerView, Inspector, SecretAudit, SecretFileView, SecretVariable, ServiceView,
};
pub use migrate::{DatabaseDriver, MigrationDeps, MigrationPlan, Migrator, PostgresDriver};
pub use operate::ContainerOperator;
pub use prune::Pruner;
pub use rollback::Rollbacks;
pub use status::{ServiceSync, SyncStatuses};
pub use sync::{Outcome, Plan, PlannedService, SyncStatus, Synchronizer};
pub use users::{Audit, MIN_PASSWORD_LENGTH, Users};

use ports::{ServiceCatalog, ServiceDefinition};

/// Compose names a project after its directory: lowercased, and anything but
/// letters, digits, `-` and `_` dropped (`my.app` is `myapp`).
fn project_name(service: &str) -> String {
    service
        .to_lowercase()
        .chars()
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_'))
        .collect()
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

#[cfg(test)]
mod tests {
    use super::project_name;

    #[test]
    fn names_a_project_as_compose_does() {
        assert_eq!(project_name("Web"), "web");
        assert_eq!(project_name("my.app v2"), "myappv2");
        assert_eq!(project_name("db-1_x"), "db-1_x");
    }
}
