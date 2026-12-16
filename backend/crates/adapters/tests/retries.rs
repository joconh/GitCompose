use chrono::{DateTime, Utc};
use git_compose_adapters::store::SqliteStore;
use git_compose_application::ports::{DeployHistory, PendingRetry, RetryQueue};

fn at(text: &str) -> DateTime<Utc> {
    text.parse().unwrap()
}

fn retry(service: &str, failures: u32, due: &str) -> PendingRetry {
    PendingRetry {
        service: service.into(),
        failures,
        due: at(due),
        recreate: false,
    }
}

fn store(dir: &tempfile::TempDir) -> SqliteStore {
    SqliteStore::open(&dir.path().join("state.db"), 50).unwrap()
}

#[tokio::test]
async fn gives_back_a_scheduled_retry_until_it_is_cleared() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir);
    assert_eq!(store.get("web").await.unwrap(), None);
    let pending = retry("web", 2, "2026-03-10T09:10:07.250Z");
    store.schedule(&pending).await.unwrap();
    assert_eq!(store.get("web").await.unwrap(), Some(pending));
    store.clear("web").await.unwrap();
    assert_eq!(store.get("web").await.unwrap(), None);
    // Clearing what is not there is not an error.
    store.clear("web").await.unwrap();
}

#[tokio::test]
async fn a_service_has_one_retry_and_scheduling_replaces_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir);
    store
        .schedule(&retry("web", 1, "2026-03-10T09:00:00Z"))
        .await
        .unwrap();
    let later = retry("web", 2, "2026-03-10T09:05:00Z");
    store.schedule(&later).await.unwrap();
    assert_eq!(store.get("web").await.unwrap(), Some(later.clone()));
    assert_eq!(
        store.due(at("2026-03-11T00:00:00Z")).await.unwrap(),
        [later]
    );
}

#[tokio::test]
async fn lists_only_what_is_due_earliest_first() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir);
    for pending in [
        retry("c", 1, "2026-03-10T09:30:00Z"),
        retry("a", 1, "2026-03-10T09:20:00Z"),
        retry("b", 1, "2026-03-10T09:10:00Z"),
    ] {
        store.schedule(&pending).await.unwrap();
    }
    let due: Vec<_> = store
        .due(at("2026-03-10T09:20:00Z"))
        .await
        .unwrap()
        .into_iter()
        .map(|r| r.service)
        .collect();
    assert_eq!(due, ["b", "a"], "due exactly now counts");
    assert!(
        store
            .due(at("2026-03-10T09:00:00Z"))
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn knows_the_earliest_time_of_all() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir);
    assert_eq!(store.next_due().await.unwrap(), None);
    store
        .schedule(&retry("b", 1, "2026-03-10T09:30:00Z"))
        .await
        .unwrap();
    store
        .schedule(&retry("a", 1, "2026-03-10T09:10:00Z"))
        .await
        .unwrap();
    assert_eq!(
        store.next_due().await.unwrap(),
        Some(at("2026-03-10T09:10:00Z"))
    );
}

#[tokio::test]
async fn a_retry_survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let pending = retry("web", 3, "2026-03-10T09:10:00Z");
    store(&dir).schedule(&pending).await.unwrap();
    assert_eq!(store(&dir).get("web").await.unwrap(), Some(pending));
}

#[tokio::test]
async fn upgrades_a_database_from_the_first_release_and_keeps_its_history() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.db");
    {
        // As schema version 1 left it: the deploys table only.
        let connection = rusqlite::Connection::open(&path).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE deploys (
                    id INTEGER PRIMARY KEY AUTOINCREMENT, service TEXT NOT NULL,
                    commit_hash TEXT NOT NULL, trigger TEXT NOT NULL,
                    started_at TEXT NOT NULL, finished_at TEXT NOT NULL,
                    outcome TEXT NOT NULL, output TEXT NOT NULL);
                 CREATE INDEX deploys_by_service ON deploys (service, id);
                 INSERT INTO deploys VALUES (1, 'web', 'abc', 'sync',
                    '2026-03-10T09:00:00.000Z', '2026-03-10T09:00:01.000Z', 'succeeded', '');
                 PRAGMA user_version = 1;",
            )
            .unwrap();
    }
    let store = SqliteStore::open(&path, 50).unwrap();
    assert_eq!(store.recent("web", 10).await.unwrap().len(), 1);
    let pending = retry("web", 1, "2026-03-10T09:10:00Z");
    store.schedule(&pending).await.unwrap();
    assert_eq!(store.get("web").await.unwrap(), Some(pending));
}

#[tokio::test]
async fn remembers_that_a_recreate_is_owed() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir);
    let mut pending = retry("web", 1, "2026-03-10T09:10:00Z");
    pending.recreate = true;
    store.schedule(&pending).await.unwrap();
    assert_eq!(store.get("web").await.unwrap(), Some(pending.clone()));
    assert_eq!(
        store.due(at("2026-03-11T00:00:00Z")).await.unwrap(),
        [pending]
    );
}

#[tokio::test]
async fn upgrades_a_database_with_retries_waiting_without_losing_them() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.db");
    {
        // Schema version 2: retries had no recreate column.
        let connection = rusqlite::Connection::open(&path).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE deploys (
                    id INTEGER PRIMARY KEY AUTOINCREMENT, service TEXT NOT NULL,
                    commit_hash TEXT NOT NULL, trigger TEXT NOT NULL,
                    started_at TEXT NOT NULL, finished_at TEXT NOT NULL,
                    outcome TEXT NOT NULL, output TEXT NOT NULL);
                 CREATE INDEX deploys_by_service ON deploys (service, id);
                 CREATE TABLE retries (
                    service TEXT PRIMARY KEY, failures INTEGER NOT NULL, due TEXT NOT NULL);
                 CREATE INDEX retries_by_time ON retries (due);
                 INSERT INTO retries VALUES ('web', 2, '2026-03-10T09:10:00.000Z');
                 PRAGMA user_version = 2;",
            )
            .unwrap();
    }
    let store = SqliteStore::open(&path, 50).unwrap();
    // A retry queued by the older agent is not a recreate.
    assert_eq!(
        store.get("web").await.unwrap(),
        Some(retry("web", 2, "2026-03-10T09:10:00Z"))
    );
}
