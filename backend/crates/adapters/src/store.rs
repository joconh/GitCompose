//! State that outlives the process, in one SQLite file.

use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, SecondsFormat, Utc};
use git_compose_application::error::{Error, Result};
use git_compose_application::ports::{
    ActionLog, AuditEntry, AuditLog, DeployHistory, DeployedCompose, DeployedComposes, NewUser,
    Pause, Pauses, PendingRetry, RetryQueue, UserStops, UserStore,
};
use git_compose_domain::actions::{ActionRun, Outcome as ActionOutcome};
use git_compose_domain::deploy::{DeployRecord, Outcome, Trigger};
use git_compose_domain::user::{Role, Source, User};
use rusqlite::types::Type;
use rusqlite::{Connection, params};

use crate::{blocking, external};

/// Each entry upgrades the schema by one version, in order. Never edit one
/// that has been released: add another.
const MIGRATIONS: &[&str] = &[
    "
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
",
    "
    CREATE TABLE retries (
        service  TEXT PRIMARY KEY,
        failures INTEGER NOT NULL,
        due      TEXT NOT NULL
    );
    CREATE INDEX retries_by_time ON retries (due);
",
    "
    ALTER TABLE retries ADD COLUMN recreate INTEGER NOT NULL DEFAULT 0;
",
    "
    CREATE TABLE deployed_composes (
        service     TEXT PRIMARY KEY,
        commit_hash TEXT NOT NULL,
        content     TEXT NOT NULL
    );
",
    "
    CREATE TABLE user_stops (
        container_id TEXT PRIMARY KEY
    );
",
    "
    CREATE TABLE pauses (
        service     TEXT PRIMARY KEY,
        commit_hash TEXT NOT NULL,
        since       TEXT NOT NULL
    );
",
    "
    CREATE TABLE action_runs (
        id          INTEGER PRIMARY KEY AUTOINCREMENT,
        service     TEXT NOT NULL,
        action      TEXT NOT NULL,
        started_at  TEXT NOT NULL,
        finished_at TEXT NOT NULL,
        outcome     TEXT NOT NULL,
        output      TEXT NOT NULL
    );
    CREATE INDEX action_runs_by_service ON action_runs (service, id);
",
    "
    CREATE TABLE users (
        id            INTEGER PRIMARY KEY AUTOINCREMENT,
        username      TEXT NOT NULL UNIQUE COLLATE NOCASE,
        password_hash TEXT,
        role          TEXT NOT NULL,
        source        TEXT NOT NULL,
        oidc_subject  TEXT UNIQUE,
        email         TEXT,
        disabled      INTEGER NOT NULL DEFAULT 0,
        must_change   INTEGER NOT NULL DEFAULT 0,
        created_at    TEXT NOT NULL,
        last_login    TEXT
    );
    CREATE TABLE audit (
        id      INTEGER PRIMARY KEY AUTOINCREMENT,
        at      TEXT NOT NULL,
        actor   TEXT NOT NULL,
        action  TEXT NOT NULL,
        target  TEXT NOT NULL,
        outcome TEXT NOT NULL
    );
",
];

/// Audit entries kept.
const AUDIT_KEPT: i64 = 10_000;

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

    /// Writes a consistent copy of the database at `from` to the new file `to`,
    /// while the agent may be using it. `to` must not exist. The copy is a
    /// single file (no `-wal`), readable only by its owner.
    pub fn backup(from: &Path, to: &Path) -> Result<()> {
        use rusqlite::OpenFlags;
        if to.exists() {
            return Err(Error::Invalid(format!("{} already exists", to.display())));
        }
        if !from.exists() {
            return Err(Error::NotFound(format!("the database {}", from.display())));
        }
        let source = Connection::open_with_flags(from, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(external)?;
        source
            .busy_timeout(Duration::from_secs(30))
            .map_err(external)?;
        let target = to
            .to_str()
            .ok_or_else(|| Error::Invalid("The path is not valid UTF-8".into()))?;
        source
            .execute("VACUUM INTO ?1", [target])
            .map_err(external)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(to, fs::Permissions::from_mode(0o600)).map_err(external)?;
        }
        Ok(())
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

fn retry_from(row: &rusqlite::Row<'_>) -> rusqlite::Result<PendingRetry> {
    let failures: i64 = row.get(1)?;
    let due: String = row.get(2)?;
    let recreate: i64 = row.get(3)?;
    Ok(PendingRetry {
        service: row.get(0)?,
        failures: u32::try_from(failures).map_err(|e| conversion(e.to_string()))?,
        due: time(&due)?,
        recreate: recreate != 0,
    })
}

#[async_trait]
impl RetryQueue for SqliteStore {
    async fn get(&self, service: &str) -> Result<Option<PendingRetry>> {
        let service = service.to_string();
        self.with(move |connection| {
            let mut statement = connection.prepare(
                "SELECT service, failures, due, recreate FROM retries WHERE service = ?1",
            )?;
            let mut rows = statement.query_map(params![service], retry_from)?;
            rows.next().transpose()
        })
        .await
    }

    async fn schedule(&self, retry: &PendingRetry) -> Result<()> {
        let retry = retry.clone();
        self.with(move |connection| {
            connection
                .execute(
                    "INSERT INTO retries (service, failures, due, recreate) VALUES (?1, ?2, ?3, ?4)
                     ON CONFLICT (service) DO UPDATE SET
                        failures = ?2, due = ?3, recreate = ?4",
                    params![
                        retry.service,
                        i64::from(retry.failures),
                        text(retry.due),
                        i64::from(retry.recreate)
                    ],
                )
                .map(|_| ())
        })
        .await
    }

    async fn clear(&self, service: &str) -> Result<()> {
        let service = service.to_string();
        self.with(move |connection| {
            connection
                .execute("DELETE FROM retries WHERE service = ?1", params![service])
                .map(|_| ())
        })
        .await
    }

    async fn due(&self, now: DateTime<Utc>) -> Result<Vec<PendingRetry>> {
        self.with(move |connection| {
            let mut statement = connection.prepare(
                "SELECT service, failures, due, recreate FROM retries WHERE due <= ?1 ORDER BY due, service",
            )?;
            statement
                .query_map(params![text(now)], retry_from)?
                .collect()
        })
        .await
    }

    async fn next_due(&self) -> Result<Option<DateTime<Utc>>> {
        self.with(move |connection| {
            let due: Option<String> =
                connection.query_row("SELECT MIN(due) FROM retries", [], |row| row.get(0))?;
            due.as_deref().map(time).transpose()
        })
        .await
    }
}

#[async_trait]
impl DeployedComposes for SqliteStore {
    async fn save(&self, service: &str, deployed: &DeployedCompose) -> Result<()> {
        let service = service.to_string();
        let deployed = deployed.clone();
        self.with(move |connection| {
            connection
                .execute(
                    "INSERT INTO deployed_composes (service, commit_hash, content)
                     VALUES (?1, ?2, ?3)
                     ON CONFLICT (service) DO UPDATE SET commit_hash = ?2, content = ?3",
                    params![service, deployed.commit, deployed.content],
                )
                .map(drop)
        })
        .await
    }

    async fn last(&self, service: &str) -> Result<Option<DeployedCompose>> {
        let service = service.to_string();
        self.with(move |connection| {
            let mut statement = connection
                .prepare("SELECT commit_hash, content FROM deployed_composes WHERE service = ?1")?;
            let mut rows = statement.query_map(params![service], |row| {
                Ok(DeployedCompose {
                    commit: row.get(0)?,
                    content: row.get(1)?,
                })
            })?;
            rows.next().transpose()
        })
        .await
    }

    async fn names(&self) -> Result<Vec<String>> {
        self.with(|connection| {
            let mut statement =
                connection.prepare("SELECT service FROM deployed_composes ORDER BY service")?;
            statement
                .query_map([], |row| row.get(0))?
                .collect::<std::result::Result<_, _>>()
        })
        .await
    }

    async fn forget(&self, service: &str) -> Result<()> {
        let service = service.to_string();
        self.with(move |connection| {
            connection
                .execute(
                    "DELETE FROM deployed_composes WHERE service = ?1",
                    params![service],
                )
                .map(drop)
        })
        .await
    }
}

#[async_trait]
impl UserStops for SqliteStore {
    async fn mark(&self, container_id: &str) -> Result<()> {
        let id = container_id.to_string();
        self.with(move |connection| {
            connection
                .execute(
                    "INSERT OR IGNORE INTO user_stops (container_id) VALUES (?1)",
                    params![id],
                )
                .map(drop)
        })
        .await
    }

    async fn clear(&self, container_id: &str) -> Result<()> {
        let id = container_id.to_string();
        self.with(move |connection| {
            connection
                .execute(
                    "DELETE FROM user_stops WHERE container_id = ?1",
                    params![id],
                )
                .map(drop)
        })
        .await
    }

    async fn stopped(&self) -> Result<std::collections::HashSet<String>> {
        self.with(|connection| {
            let mut statement = connection.prepare("SELECT container_id FROM user_stops")?;
            statement
                .query_map([], |row| row.get(0))?
                .collect::<std::result::Result<_, _>>()
        })
        .await
    }
}

#[async_trait]
impl Pauses for SqliteStore {
    async fn pause(&self, pause: &Pause) -> Result<()> {
        let pause = pause.clone();
        self.with(move |connection| {
            connection
                .execute(
                    "INSERT INTO pauses (service, commit_hash, since) VALUES (?1, ?2, ?3)
                     ON CONFLICT (service) DO UPDATE SET commit_hash = ?2, since = ?3",
                    params![pause.service, pause.commit, text(pause.since)],
                )
                .map(drop)
        })
        .await
    }

    async fn resume(&self, service: &str) -> Result<()> {
        let service = service.to_string();
        self.with(move |connection| {
            connection
                .execute("DELETE FROM pauses WHERE service = ?1", params![service])
                .map(drop)
        })
        .await
    }

    async fn get(&self, service: &str) -> Result<Option<Pause>> {
        let service = service.to_string();
        self.with(move |connection| {
            let mut statement = connection
                .prepare("SELECT service, commit_hash, since FROM pauses WHERE service = ?1")?;
            let mut rows = statement.query_map(params![service], |row| {
                let since: String = row.get(2)?;
                Ok(Pause {
                    service: row.get(0)?,
                    commit: row.get(1)?,
                    since: since.parse().map_err(|e| {
                        rusqlite::Error::FromSqlConversionFailure(2, Type::Text, Box::new(e))
                    })?,
                })
            })?;
            rows.next().transpose()
        })
        .await
    }
}

#[async_trait]
impl ActionLog for SqliteStore {
    async fn record(&self, run: &ActionRun) -> Result<()> {
        let run = run.clone();
        let keep = i64::try_from(self.keep).unwrap_or(i64::MAX);
        self.with(move |connection| {
            let transaction = connection.transaction()?;
            transaction.execute(
                "INSERT INTO action_runs
                    (service, action, started_at, finished_at, outcome, output)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    run.service,
                    run.action,
                    text(run.started_at),
                    text(run.finished_at),
                    run.outcome.as_str(),
                    run.output,
                ],
            )?;
            transaction.execute(
                "DELETE FROM action_runs WHERE service = ?1 AND id NOT IN
                    (SELECT id FROM action_runs WHERE service = ?1 ORDER BY id DESC LIMIT ?2)",
                params![run.service, keep],
            )?;
            transaction.commit()
        })
        .await
    }

    async fn recent(&self, service: &str, limit: usize) -> Result<Vec<ActionRun>> {
        let service = service.to_string();
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        self.with(move |connection| {
            let mut statement = connection.prepare(
                "SELECT service, action, started_at, finished_at, outcome, output
                 FROM action_runs WHERE service = ?1 ORDER BY id DESC LIMIT ?2",
            )?;
            let rows = statement.query_map(params![service, limit], |row| {
                let started: String = row.get(2)?;
                let finished: String = row.get(3)?;
                let outcome: String = row.get(4)?;
                Ok(ActionRun {
                    service: row.get(0)?,
                    action: row.get(1)?,
                    started_at: time(&started)?,
                    finished_at: time(&finished)?,
                    outcome: ActionOutcome::parse(&outcome)
                        .ok_or_else(|| conversion(format!("unknown outcome {outcome:?}")))?,
                    output: row.get(5)?,
                })
            })?;
            rows.collect()
        })
        .await
    }
}

const USER_COLUMNS: &str = "id, username, role, source, email, disabled, must_change, created_at, last_login, password_hash";

fn user_of(row: &rusqlite::Row<'_>) -> rusqlite::Result<(User, Option<String>)> {
    let role: String = row.get(2)?;
    let source: String = row.get(3)?;
    let last_login: Option<String> = row.get(8)?;
    let created: String = row.get(7)?;
    let user = User {
        id: row.get(0)?,
        username: row.get(1)?,
        role: Role::parse(&role).ok_or_else(|| conversion(format!("unknown role {role}")))?,
        source: Source::parse(&source)
            .ok_or_else(|| conversion(format!("unknown source {source}")))?,
        email: row.get(4)?,
        disabled: row.get::<_, i64>(5)? != 0,
        must_change: row.get::<_, i64>(6)? != 0,
        created_at: time(&created)?,
        last_login: last_login.as_deref().map(time).transpose()?,
    };
    Ok((user, row.get(9)?))
}

fn is_taken(error: &rusqlite::Error) -> bool {
    matches!(
        error,
        rusqlite::Error::SqliteFailure(e, _) if e.code == rusqlite::ErrorCode::ConstraintViolation
    )
}

#[async_trait]
impl UserStore for SqliteStore {
    async fn create(&self, user: &NewUser, at: DateTime<Utc>) -> Result<User> {
        let user = user.clone();
        let created = self
            .with(move |connection| {
                let inserted = connection.execute(
                    "INSERT INTO users
                        (username, password_hash, role, source, oidc_subject, email, must_change, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![
                        user.username,
                        user.password_hash,
                        user.role.as_str(),
                        user.source.as_str(),
                        user.oidc_subject,
                        user.email,
                        i64::from(user.must_change),
                        text(at),
                    ],
                );
                match inserted {
                    Ok(_) => {
                        let id = connection.last_insert_rowid();
                        connection
                            .query_row(
                                &format!("SELECT {USER_COLUMNS} FROM users WHERE id = ?1"),
                                [id],
                                user_of,
                            )
                            .map(|(user, _)| Some(user))
                    }
                    Err(error) if is_taken(&error) => Ok(None),
                    Err(error) => Err(error),
                }
            })
            .await?;
        created.ok_or_else(|| Error::Invalid("That username is taken".into()))
    }

    async fn get(&self, id: i64) -> Result<Option<User>> {
        self.with(move |connection| {
            connection
                .query_row(
                    &format!("SELECT {USER_COLUMNS} FROM users WHERE id = ?1"),
                    [id],
                    user_of,
                )
                .map(|(user, _)| Some(user))
                .or_else(none_if_missing)
        })
        .await
    }

    async fn find(&self, username: &str) -> Result<Option<(User, Option<String>)>> {
        let username = username.to_string();
        self.with(move |connection| {
            connection
                .query_row(
                    &format!("SELECT {USER_COLUMNS} FROM users WHERE username = ?1"),
                    [username],
                    user_of,
                )
                .map(Some)
                .or_else(none_if_missing)
        })
        .await
    }

    async fn find_subject(&self, subject: &str) -> Result<Option<User>> {
        let subject = subject.to_string();
        self.with(move |connection| {
            connection
                .query_row(
                    &format!("SELECT {USER_COLUMNS} FROM users WHERE oidc_subject = ?1"),
                    [subject],
                    user_of,
                )
                .map(|(user, _)| Some(user))
                .or_else(none_if_missing)
        })
        .await
    }

    async fn list(&self) -> Result<Vec<User>> {
        self.with(|connection| {
            let mut statement = connection.prepare(&format!(
                "SELECT {USER_COLUMNS} FROM users ORDER BY username COLLATE NOCASE"
            ))?;
            statement
                .query_map([], user_of)?
                .map(|row| row.map(|(user, _)| user))
                .collect()
        })
        .await
    }

    async fn set_role(&self, id: i64, role: Role) -> Result<()> {
        self.with(move |c| {
            c.execute(
                "UPDATE users SET role = ?2 WHERE id = ?1",
                params![id, role.as_str()],
            )
            .map(|_| ())
        })
        .await
    }

    async fn set_email(&self, id: i64, email: Option<&str>) -> Result<()> {
        let email = email.map(str::to_string);
        self.with(move |c| {
            c.execute(
                "UPDATE users SET email = ?2 WHERE id = ?1",
                params![id, email],
            )
            .map(|_| ())
        })
        .await
    }

    async fn set_disabled(&self, id: i64, disabled: bool) -> Result<()> {
        self.with(move |c| {
            c.execute(
                "UPDATE users SET disabled = ?2 WHERE id = ?1",
                params![id, i64::from(disabled)],
            )
            .map(|_| ())
        })
        .await
    }

    async fn set_password(&self, id: i64, hash: &str, must_change: bool) -> Result<()> {
        let hash = hash.to_string();
        self.with(move |c| {
            c.execute(
                "UPDATE users SET password_hash = ?2, must_change = ?3 WHERE id = ?1",
                params![id, hash, i64::from(must_change)],
            )
            .map(|_| ())
        })
        .await
    }

    async fn delete(&self, id: i64) -> Result<()> {
        self.with(move |c| {
            c.execute("DELETE FROM users WHERE id = ?1", [id])
                .map(|_| ())
        })
        .await
    }

    async fn touch_login(&self, id: i64, at: DateTime<Utc>) -> Result<()> {
        self.with(move |c| {
            c.execute(
                "UPDATE users SET last_login = ?2 WHERE id = ?1",
                params![id, text(at)],
            )
            .map(|_| ())
        })
        .await
    }

    async fn enabled_admins(&self) -> Result<usize> {
        self.with(|c| {
            c.query_row(
                "SELECT COUNT(*) FROM users WHERE role = 'admin' AND disabled = 0",
                [],
                |row| row.get::<_, i64>(0),
            )
            .map(|n| usize::try_from(n).unwrap_or(0))
        })
        .await
    }
}

fn none_if_missing<T>(error: rusqlite::Error) -> rusqlite::Result<Option<T>> {
    match error {
        rusqlite::Error::QueryReturnedNoRows => Ok(None),
        other => Err(other),
    }
}

#[async_trait]
impl AuditLog for SqliteStore {
    async fn record(&self, entry: &AuditEntry) -> Result<()> {
        let entry = entry.clone();
        self.with(move |connection| {
            let transaction = connection.transaction()?;
            transaction.execute(
                "INSERT INTO audit (at, actor, action, target, outcome) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![text(entry.at), entry.actor, entry.action, entry.target, entry.outcome],
            )?;
            transaction.execute(
                "DELETE FROM audit WHERE id <= (SELECT MAX(id) FROM audit) - ?1",
                [AUDIT_KEPT],
            )?;
            transaction.commit()
        })
        .await
    }

    async fn recent(&self, limit: usize) -> Result<Vec<AuditEntry>> {
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        self.with(move |connection| {
            let mut statement = connection.prepare(
                "SELECT at, actor, action, target, outcome FROM audit ORDER BY id DESC LIMIT ?1",
            )?;
            statement
                .query_map([limit], |row| {
                    let at: String = row.get(0)?;
                    Ok(AuditEntry {
                        at: time(&at)?,
                        actor: row.get(1)?,
                        action: row.get(2)?,
                        target: row.get(3)?,
                        outcome: row.get(4)?,
                    })
                })?
                .collect()
        })
        .await
    }
}
