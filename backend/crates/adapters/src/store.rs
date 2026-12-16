//! State that outlives the process, in one SQLite file.

use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, SecondsFormat, Utc};
use git_compose_application::error::{Error, Result};
use git_compose_application::ports::DeployHistory;
use git_compose_domain::deploy::{DeployRecord, Outcome, Trigger};
use rusqlite::types::Type;
use rusqlite::{Connection, params};

use crate::{blocking, external};

/// Each entry upgrades the schema by one version, in order. Never edit one
/// that has been released: add another.
const MIGRATIONS: &[&str] = &["
    CREATE TABLE deploys (
        id          INTEGER PRIMARY KEY AUTOINCREMENT,
        service     TEXT NOT NULL,
        commit_hash TEXT NOT NULL,
        trigger     TEXT NOT NULL,
        started_at  TEXT NOT NULL,
        finished_at TEXT NOT NULL,
        outcome     TEXT NOT NULL,
        output      TEXT NOT NULL
    );
    CREATE INDEX deploys_by_service ON deploys (service, id);
"];

pub struct SqliteStore {
    connection: Arc<Mutex<Connection>>,
    /// Deploys kept per service.
    keep: usize,
}

impl SqliteStore {
    /// Opens the database, creating it and its directory if needed, and brings
    /// the schema up to date.
    pub fn open(path: &Path, keep: usize) -> Result<Self> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(external)?;
        }
        let mut connection = Connection::open(path).map_err(external)?;
        connection
            .busy_timeout(Duration::from_secs(5))
            .map_err(external)?;
        // Fails on a file that is not a database.
        connection
            .pragma_update(None, "journal_mode", "WAL")
            .map_err(external)?;
        upgrade(&mut connection)?;
        Ok(Self {
            connection: Arc::new(Mutex::new(connection)),
            keep,
        })
    }

    async fn with<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut Connection) -> rusqlite::Result<T> + Send + 'static,
    ) -> Result<T> {
        let connection = self.connection.clone();
        blocking(move || {
            let mut connection = connection.lock().expect("database lock poisoned");
            work(&mut connection).map_err(external)
        })
        .await
    }
}

fn upgrade(connection: &mut Connection) -> Result<()> {
    let current: i64 = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(external)?;
    let current = usize::try_from(current).unwrap_or(usize::MAX);
    if current > MIGRATIONS.len() {
        return Err(Error::Invalid(format!(
            "The state database is version {current}, written by a newer agent than this one \
             (which knows up to {})",
            MIGRATIONS.len()
        )));
    }
    for (index, statements) in MIGRATIONS.iter().enumerate().skip(current) {
        let transaction = connection.transaction().map_err(external)?;
        transaction.execute_batch(statements).map_err(external)?;
        transaction
            .pragma_update(
                None,
                "user_version",
                i64::try_from(index + 1).unwrap_or(i64::MAX),
            )
            .map_err(external)?;
        transaction.commit().map_err(external)?;
    }
    Ok(())
}

fn conversion(message: String) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(0, Type::Text, message.into())
}

fn text(time: DateTime<Utc>) -> String {
    time.to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn time(value: &str) -> rusqlite::Result<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(value)
        .map(|t| t.with_timezone(&Utc))
        .map_err(|e| conversion(e.to_string()))
}

#[async_trait]
impl DeployHistory for SqliteStore {
    async fn record(&self, record: &DeployRecord) -> Result<()> {
        let record = record.clone();
        let keep = i64::try_from(self.keep).unwrap_or(i64::MAX);
        self.with(move |connection| {
            let transaction = connection.transaction()?;
            transaction.execute(
                "INSERT INTO deploys
                    (service, commit_hash, trigger, started_at, finished_at, outcome, output)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    record.service,
                    record.commit,
                    record.trigger.as_str(),
                    text(record.started_at),
                    text(record.finished_at),
                    record.outcome.as_str(),
                    record.output,
                ],
            )?;
            transaction.execute(
                "DELETE FROM deploys WHERE service = ?1 AND id NOT IN
                    (SELECT id FROM deploys WHERE service = ?1 ORDER BY id DESC LIMIT ?2)",
                params![record.service, keep],
            )?;
            transaction.commit()
        })
        .await
    }

    async fn recent(&self, service: &str, limit: usize) -> Result<Vec<DeployRecord>> {
        let service = service.to_string();
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        self.with(move |connection| {
            let mut statement = connection.prepare(
                "SELECT service, commit_hash, trigger, started_at, finished_at, outcome, output
                 FROM deploys WHERE service = ?1 ORDER BY id DESC LIMIT ?2",
            )?;
            let rows = statement.query_map(params![service, limit], |row| {
                let trigger: String = row.get(2)?;
                let started: String = row.get(3)?;
                let finished: String = row.get(4)?;
                let outcome: String = row.get(5)?;
                Ok(DeployRecord {
                    service: row.get(0)?,
                    commit: row.get(1)?,
                    trigger: Trigger::parse(&trigger)
                        .ok_or_else(|| conversion(format!("unknown trigger {trigger:?}")))?,
                    started_at: time(&started)?,
                    finished_at: time(&finished)?,
                    outcome: Outcome::parse(&outcome)
                        .ok_or_else(|| conversion(format!("unknown outcome {outcome:?}")))?,
                    output: row.get(6)?,
                })
            })?;
            rows.collect()
        })
        .await
    }
}
