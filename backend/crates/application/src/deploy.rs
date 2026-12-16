use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use git_compose_domain::secrets::{externalize, find_placeholders};

use crate::error::{Error, Result};
use crate::find_service;
use crate::migrate::Migrator;
use crate::ports::*;

pub struct Deployer {
    catalog: Arc<dyn ServiceCatalog>,
    compose: Arc<dyn ComposeRunner>,
    secrets: Arc<dyn SecretStore>,
    notifier: Arc<dyn Notifier>,
    migrator: Migrator,
    /// One lock per service, so scheduled and manual deploys cannot overlap.
    locks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    closing: AtomicBool,
    /// Read-held by every deploy; writing therefore waits for all of them.
    active: tokio::sync::RwLock<()>,
}

impl Deployer {
    pub fn new(
        catalog: Arc<dyn ServiceCatalog>,
        compose: Arc<dyn ComposeRunner>,
        secrets: Arc<dyn SecretStore>,
        notifier: Arc<dyn Notifier>,
        migrator: Migrator,
    ) -> Self {
        Self {
            catalog,
            compose,
            secrets,
            notifier,
            migrator,
            locks: Mutex::default(),
            closing: AtomicBool::new(false),
            active: tokio::sync::RwLock::default(),
        }
    }

    /// Stops accepting deploys and waits for the running ones, so that no
    /// migration is abandoned with its database half moved.
    pub async fn shutdown(&self) {
        self.closing.store(true, Ordering::SeqCst);
        let _idle = self.active.write().await;
    }

    pub async fn deploy(&self, name: &str) -> Result<()> {
        let service = find_service(self.catalog.as_ref(), name).await?;
        let lock = self
            .locks
            .lock()
            .expect("lock map poisoned")
            .entry(service.name.clone())
            .or_default()
            .clone();
        // Fails once `shutdown` is waiting for the write half.
        let active = self.active.try_read();
        let _guard = lock.lock().await;
        // Checked after queueing: shutdown may have begun in the meantime.
        if active.is_err() || self.closing.load(Ordering::SeqCst) {
            return Err(self.skip(name).await);
        }

        let result = self.deploy_locked(&service).await;
        match &result {
            Ok(()) => {
                self.notifier
                    .success(&format!("Deployed successfully:\n`{name}`"))
                    .await
            }
            Err(error) => {
                self.notifier
                    .failure(&format!("Deployment failed for `{name}`:\n{error}"))
                    .await
            }
        }
        result
    }

    async fn skip(&self, name: &str) -> Error {
        let reason = "The agent is shutting down";
        self.notifier
            .failure(&format!(
                "Deployment skipped for `{name}`:\n{reason}. Redeploy it after the restart."
            ))
            .await;
        Error::Unavailable(reason.into())
    }

    async fn deploy_locked(&self, service: &ServiceDefinition) -> Result<()> {
        // Secrets first: nothing may be migrated if the deploy cannot follow.
        let injection = self.resolve_secrets(service).await?;
        if let Some(plan) = self.migrator.plan(service).await? {
            self.migrator.run(&plan).await?;
        }
        self.compose.up(service, injection).await
    }

    /// The compose file with its secrets taken out, or `None` if it has none.
    async fn resolve_secrets(&self, service: &ServiceDefinition) -> Result<Option<Injection>> {
        let content = self.catalog.read_compose(service).await?;
        let placeholders = find_placeholders(&content);
        if placeholders.is_empty() {
            return Ok(None);
        }
        if let Err(error) = self.secrets.refresh().await {
            tracing::warn!(%error, "vault refresh failed");
        }
        let mut items = HashMap::new();
        for placeholder in &placeholders {
            if !items.contains_key(&placeholder.item) {
                let item = self.secrets.item(&placeholder.item).await?;
                items.insert(placeholder.item.clone(), item);
            }
        }
        let resolved = externalize(&content, |p| {
            items
                .get(&p.item)?
                .as_ref()?
                .field(&p.field)
                .map(str::to_string)
        })
        .map_err(|missing| {
            let list: Vec<_> = missing.iter().map(ToString::to_string).collect();
            Error::Invalid(format!("Unresolved secrets: {}", list.join(", ")))
        })?;
        if resolved
            .variables
            .iter()
            .any(|(_, value)| value.contains('$'))
        {
            // Since 1.1 secrets are literal; `$$` used to be needed to get one `$`.
            tracing::warn!(
                service = %service.name,
                "a secret contains `$`; it is passed to Compose as it is, without `$$` escaping"
            );
        }
        Ok(Some(Injection {
            content: resolved.content,
            variables: resolved.variables,
        }))
    }
}
