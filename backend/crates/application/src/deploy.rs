use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use chrono::{DateTime, Utc};
use git_compose_domain::deploy::{
    DeployRecord, MAX_ATTEMPTS, MAX_OUTPUT, Outcome, Trigger, next_attempt, scrub, truncate_tail,
};
use git_compose_domain::secrets::{externalize, find_placeholders};

use crate::error::{Error, Result};
use crate::find_service;
use crate::migrate::Migrator;
use crate::ports::*;

/// What a [`Deployer`] works with.
pub struct DeployDeps {
    pub catalog: Arc<dyn ServiceCatalog>,
    pub compose: Arc<dyn ComposeRunner>,
    pub secrets: Arc<dyn SecretStore>,
    pub notifier: Arc<dyn Notifier>,
    pub migrator: Migrator,
    pub git: Arc<dyn GitRepository>,
    pub history: Arc<dyn DeployHistory>,
    pub deployed: Arc<dyn DeployedComposes>,
    pub retries: Arc<dyn RetryQueue>,
    pub clock: Arc<dyn Clock>,
}

pub struct Deployer {
    deps: DeployDeps,
    /// One lock per service, so scheduled and manual deploys cannot overlap.
    locks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    closing: AtomicBool,
    /// Read-held by every deploy; writing therefore waits for all of them.
    active: tokio::sync::RwLock<()>,
}

impl Deployer {
    pub fn new(deps: DeployDeps) -> Self {
        Self {
            deps,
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

    /// Whether a deploy of `name` is running or queued.
    pub fn is_deploying(&self, name: &str) -> bool {
        self.locks
            .lock()
            .expect("lock map poisoned")
            .get(name)
            .is_some_and(|lock| lock.try_lock().is_err())
    }

    /// The hashes Compose would give the service's containers if it were
    /// deployed now, secrets resolved as a deploy resolves them.
    pub async fn config_hashes(
        &self,
        service: &ServiceDefinition,
    ) -> Result<std::collections::BTreeMap<String, String>> {
        let injection = self.resolve_secrets(service).await?;
        self.deps.compose.config_hashes(service, injection).await
    }

    /// A deploy someone asked for.
    pub async fn deploy(&self, name: &str) -> Result<()> {
        self.deploy_as(name, Trigger::Manual).await
    }

    pub async fn deploy_as(&self, name: &str, trigger: Trigger) -> Result<()> {
        self.deploy_with(name, trigger, false).await
    }

    /// `recreate` replaces the containers even if the compose file is
    /// unchanged. It is also done when an earlier deploy asked for it and
    /// failed, so that it is never lost.
    pub async fn deploy_with(&self, name: &str, trigger: Trigger, recreate: bool) -> Result<()> {
        let service = find_service(self.deps.catalog.as_ref(), name).await?;
        self.run(service, trigger, recreate, None).await
    }

    /// Deploys the files of an earlier commit, laid out as `service` says.
    /// A failure is not retried: the service is paused, and a retry would
    /// deploy what Git has now.
    pub async fn deploy_snapshot(&self, service: ServiceDefinition, commit: &str) -> Result<()> {
        self.run(service, Trigger::Rollback, false, Some(commit.to_string()))
            .await
    }

    /// `commit` is what the deploy is recorded against, when it is not what
    /// Git has now.
    async fn run(
        &self,
        service: ServiceDefinition,
        trigger: Trigger,
        recreate: bool,
        commit: Option<String>,
    ) -> Result<()> {
        let name = service.name.as_str();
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
            let error = self.skip(name).await;
            let now = self.deps.clock.now();
            self.remember(
                name,
                trigger,
                now,
                Outcome::Skipped,
                error.to_string(),
                &commit,
            )
            .await;
            return Err(error);
        }

        let started = self.deps.clock.now();
        let owed = match self.deps.retries.get(name).await {
            Ok(pending) => pending.is_some_and(|p| p.recreate),
            Err(error) => {
                tracing::warn!(service = name, %error, "could not read the retry queue");
                false
            }
        };
        let recreate = recreate || owed;
        // Read before the deploy: that is the file this deploy applies.
        let compose = self.deps.catalog.read_compose(&service).await.ok();
        let (result, printed) = self.deploy_locked(&service, recreate).await;
        let (outcome, output) = match &result {
            Ok(()) => (Outcome::Succeeded, printed),
            Err(error) if printed.is_empty() => (Outcome::Failed, error.to_string()),
            Err(error) => (Outcome::Failed, format!("{printed}\n\n{error}")),
        };
        self.remember(name, trigger, started, outcome, output, &commit)
            .await;
        match &result {
            Ok(()) => {
                self.keep_compose(name, compose, &commit).await;
                self.forget_retry(name).await;
                self.deps
                    .notifier
                    .success(&format!("Deployed successfully:\n`{name}`"))
                    .await
            }
            Err(error) => {
                let next = if commit.is_some() {
                    "It stays paused: roll back again, or resume it.".to_string()
                } else {
                    self.plan_retry(name, recreate).await
                };
                self.deps
                    .notifier
                    .failure(&format!("Deployment failed for `{name}`:\n{error}\n{next}"))
                    .await
            }
        }
        result
    }

    /// What the diff is later made against. Best effort, like the history.
    async fn keep_compose(&self, name: &str, compose: Option<String>, commit: &Option<String>) {
        let Some(content) = compose else { return };
        let commit = self.commit_of(commit).await;
        let deployed = DeployedCompose { commit, content };
        if let Err(error) = self.deps.deployed.save(name, &deployed).await {
            tracing::warn!(service = name, %error, "could not keep the deployed compose file");
        }
    }

    /// Best effort, like the history.
    async fn forget_retry(&self, name: &str) {
        if let Err(error) = self.deps.retries.clear(name).await {
            tracing::warn!(service = name, %error, "could not cancel the retry");
        }
    }

    /// Queues the next attempt after a failure, or gives up. Returns a line
    /// for the notification saying which.
    async fn plan_retry(&self, name: &str, recreate: bool) -> String {
        let before = match self.deps.retries.get(name).await {
            Ok(pending) => pending.map_or(0, |p| p.failures),
            Err(error) => {
                tracing::warn!(service = name, %error, "could not read the retry queue");
                0
            }
        };
        let failures = before.saturating_add(1);
        let now = self.deps.clock.now();
        let Some(due) = next_attempt(failures, now) else {
            self.forget_retry(name).await;
            return format!(
                "Giving up after {MAX_ATTEMPTS} attempts. Redeploy it, or push a change."
            );
        };
        let retry = PendingRetry {
            service: name.into(),
            failures,
            due,
            recreate,
        };
        match self.deps.retries.schedule(&retry).await {
            Ok(()) => {
                let minutes = ((due - now).num_seconds() / 60).max(1);
                let unit = if minutes == 1 { "minute" } else { "minutes" };
                format!("Will retry in {minutes} {unit}.")
            }
            Err(error) => {
                tracing::warn!(service = name, %error, "could not schedule a retry");
                "Could not schedule a retry.".into()
            }
        }
    }

    /// Best effort: a history that cannot be written must not fail the deploy.
    async fn remember(
        &self,
        name: &str,
        trigger: Trigger,
        started_at: DateTime<Utc>,
        outcome: Outcome,
        output: String,
        commit: &Option<String>,
    ) {
        let commit = self.commit_of(commit).await;
        let record = DeployRecord {
            service: name.into(),
            commit,
            trigger,
            started_at,
            finished_at: self.deps.clock.now(),
            outcome,
            output,
        };
        if let Err(error) = self.deps.history.record(&record).await {
            tracing::warn!(service = name, %error, "could not record the deploy");
        }
    }

    /// The given commit, or the one Git is at.
    async fn commit_of(&self, given: &Option<String>) -> String {
        if let Some(commit) = given {
            return commit.clone();
        }
        match self.deps.git.head().await {
            Ok(commit) => commit.hash,
            Err(_) => "unknown".into(),
        }
    }

    async fn skip(&self, name: &str) -> Error {
        let reason = "The agent is shutting down";
        self.deps
            .notifier
            .failure(&format!(
                "Deployment skipped for `{name}`:\n{reason}. Redeploy it after the restart."
            ))
            .await;
        Error::Unavailable(reason.into())
    }

    /// The result, and what compose printed with the secrets hidden.
    async fn deploy_locked(
        &self,
        service: &ServiceDefinition,
        recreate: bool,
    ) -> (Result<()>, String) {
        // Secrets first: nothing may be migrated if the deploy cannot follow.
        let injection = match self.resolve_secrets(service).await {
            Ok(injection) => injection,
            Err(error) => return (Err(error), String::new()),
        };
        if let Err(error) = self.deps.migrator.recover(service).await {
            return (Err(error), String::new());
        }
        let planned = match self.deps.migrator.plan(service).await {
            Ok(plan) => plan,
            Err(error) => return (Err(error), String::new()),
        };
        if let Some(plan) = planned
            && let Err(error) = self.deps.migrator.run(&plan).await
        {
            return (Err(error), String::new());
        }
        let secrets: Vec<String> = injection
            .iter()
            .flat_map(|i| i.variables.iter().map(|(_, value)| value.clone()))
            .collect();
        match self.deps.compose.up(service, injection, recreate).await {
            Err(error) => (Err(error), String::new()),
            Ok(run) => {
                let known: Vec<&str> = secrets.iter().map(String::as_str).collect();
                let printed = truncate_tail(&scrub(&run.output, &known), MAX_OUTPUT);
                match run.failure {
                    None => (Ok(()), printed),
                    Some(reason) => (Err(Error::External(reason)), printed),
                }
            }
        }
    }

    /// The compose file with its secrets taken out, or `None` if it has none.
    async fn resolve_secrets(&self, service: &ServiceDefinition) -> Result<Option<Injection>> {
        let content = self.deps.catalog.read_compose(service).await?;
        let placeholders = find_placeholders(&content);
        if placeholders.is_empty() {
            return Ok(None);
        }
        if let Err(error) = self.deps.secrets.refresh().await {
            tracing::warn!(%error, "vault refresh failed");
        }
        let mut items = HashMap::new();
        for placeholder in &placeholders {
            if !items.contains_key(&placeholder.item) {
                let item = self.deps.secrets.item(&placeholder.item).await?;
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
