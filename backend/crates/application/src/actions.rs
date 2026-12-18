use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use git_compose_domain::actions::{Action, ActionRun, Outcome};
use git_compose_domain::deploy::{MAX_OUTPUT, truncate_tail};

use crate::error::{Error, Result};
use crate::find_service;
use crate::ports::*;

/// Runs of a service that the history gives back.
const RECENT: usize = 20;

/// Lists and runs the custom actions of a service.
pub struct ActionRunner {
    catalog: Arc<dyn ServiceCatalog>,
    runner: Arc<dyn CommandRunner>,
    log: Arc<dyn ActionLog>,
    clock: Arc<dyn Clock>,
    /// One action at a time per service.
    locks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
}

impl ActionRunner {
    pub fn new(
        catalog: Arc<dyn ServiceCatalog>,
        runner: Arc<dyn CommandRunner>,
        log: Arc<dyn ActionLog>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            catalog,
            runner,
            log,
            clock,
            locks: Mutex::default(),
        }
    }

    pub async fn list(&self, service: &str) -> Result<Vec<Action>> {
        let service = find_service(&*self.catalog, service).await?;
        self.catalog.read_actions(&service).await
    }

    pub async fn history(&self, service: &str) -> Result<Vec<ActionRun>> {
        find_service(&*self.catalog, service).await?;
        self.log.recent(service, RECENT).await
    }

    /// Runs the action called `name`. The command is read from the file now,
    /// never taken from the caller. A command that fails is a run with the
    /// outcome `Failed`, not an error.
    pub async fn run(&self, service: &str, name: &str) -> Result<ActionRun> {
        let definition = find_service(&*self.catalog, service).await?;
        let action = self
            .catalog
            .read_actions(&definition)
            .await?
            .into_iter()
            .find(|a| a.name == name)
            .ok_or_else(|| Error::NotFound(format!("Action {name}")))?;
        let lock = self
            .locks
            .lock()
            .expect("lock map poisoned")
            .entry(service.to_string())
            .or_default()
            .clone();
        let _guard = lock.lock().await;
        let started_at = self.clock.now();
        let (outcome, output) = match self
            .runner
            .run(&definition.directory, &action.command)
            .await
        {
            Ok(run) => match run.failure {
                None => (Outcome::Succeeded, run.output),
                Some(reason) => (Outcome::Failed, format!("{}\n{reason}", run.output)),
            },
            Err(e) => (Outcome::Failed, e.to_string()),
        };
        let run = ActionRun {
            service: service.to_string(),
            action: action.name,
            started_at,
            finished_at: self.clock.now(),
            outcome,
            output: truncate_tail(output.trim(), MAX_OUTPUT),
        };
        self.log.record(&run).await?;
        tracing::info!(service, action = %run.action, outcome = run.outcome.as_str(), "action ran");
        Ok(run)
    }
}
