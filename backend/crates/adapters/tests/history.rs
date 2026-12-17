use chrono::{DateTime, Utc};
use git_compose_adapters::store::SqliteStore;
use git_compose_application::ports::DeployHistory;
use git_compose_domain::deploy::{DeployRecord, Outcome, Trigger};

fn at(text: &str) -> DateTime<Utc> {
    text.parse().unwrap()
}

fn record(service: &str, commit: &str) -> DeployRecord {
    DeployRecord {
        service: service.into(),
        commit: commit.into(),
        trigger: Trigger::Sync,
        started_at: at("2026-03-10T09:08:07Z"),
        finished_at: at("2026-03-10T09:08:09.250Z"),
        outcome: Outcome::Succeeded,
        output: String::new(),
    }
}

#[tokio::test]
async fn gives_back_what_was_recorded() {
    let dir = tempfile::tempdir().unwrap();
    let store = SqliteStore::open(&dir.path().join("state.db"), 50).unwrap();
    let mut failed = record("web", "abc");
    failed.trigger = Trigger::Retry;
    failed.outcome = Outcome::Failed;
    failed.output = "docker compose failed (exit status: 1)\nsecond line é".into();
    store.record(&failed).await.unwrap();
    assert_eq!(store.recent("web", 10).await.unwrap(), [failed]);
}

#[tokio::test]
async fn lists_the_newest_first_and_only_one_service() {
    let dir = tempfile::tempdir().unwrap();
    let store = SqliteStore::open(&dir.path().join("state.db"), 50).unwrap();
    for commit in ["one", "two", "three"] {
        store.record(&record("web", commit)).await.unwrap();
    }
    store.record(&record("db", "other")).await.unwrap();
    let commits: Vec<_> = store
        .recent("web", 2)
        .await
        .unwrap()
        .into_iter()
        .map(|r| r.commit)
        .collect();
    assert_eq!(commits, ["three", "two"]);
    assert_eq!(store.recent("db", 10).await.unwrap().len(), 1);
    assert!(store.recent("ghost", 10).await.unwrap().is_empty());
}

#[tokio::test]
async fn keeps_only_the_latest_deploys_of_each_service() {
    let dir = tempfile::tempdir().unwrap();
    let store = SqliteStore::open(&dir.path().join("state.db"), 3).unwrap();
    for n in 0..5 {
        store.record(&record("web", &n.to_string())).await.unwrap();
    }
    store.record(&record("db", "x")).await.unwrap();
    let commits: Vec<_> = store
        .recent("web", 10)
        .await
        .unwrap()
        .into_iter()
        .map(|r| r.commit)
        .collect();
    assert_eq!(commits, ["4", "3", "2"]);
    assert_eq!(store.recent("db", 10).await.unwrap().len(), 1);
}

#[tokio::test]
async fn survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.db");
    SqliteStore::open(&path, 50)
        .unwrap()
        .record(&record("web", "abc"))
        .await
        .unwrap();
    let reopened = SqliteStore::open(&path, 50).unwrap();
    assert_eq!(reopened.recent("web", 10).await.unwrap().len(), 1);
}

#[tokio::test]
async fn creates_the_missing_directories() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a/b/state.db");
    SqliteStore::open(&path, 50).unwrap();
    assert!(path.exists());
}

#[test]
fn refuses_a_database_written_by_a_newer_agent() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.db");
    SqliteStore::open(&path, 50).unwrap();
    let connection = rusqlite::Connection::open(&path).unwrap();
    connection.pragma_update(None, "user_version", 999).unwrap();
    drop(connection);
    let error = SqliteStore::open(&path, 50).err().unwrap();
    assert!(error.to_string().contains("newer"), "{error}");
}

#[test]
fn refuses_something_that_is_not_a_database() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.db");
    std::fs::write(
        &path,
        "this is not sqlite, and is long enough to be read as a header",
    )
    .unwrap();
    assert!(SqliteStore::open(&path, 50).is_err());
}

#[tokio::test]
async fn keeps_only_the_last_deployed_compose_file_of_each_service() {
    use git_compose_application::ports::{DeployedCompose, DeployedComposes};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.db");
    let store = SqliteStore::open(&path, 50).unwrap();
    assert_eq!(store.last("web").await.unwrap(), None);

    let first = DeployedCompose {
        commit: "c1".into(),
        content: "image: a\n".into(),
    };
    let second = DeployedCompose {
        commit: "c2".into(),
        content: "image: b\n".into(),
    };
    store.save("web", &first).await.unwrap();
    store.save("other", &first).await.unwrap();
    store.save("web", &second).await.unwrap();
    drop(store);

    let reopened = SqliteStore::open(&path, 50).unwrap();
    assert_eq!(reopened.last("web").await.unwrap(), Some(second));
    assert_eq!(reopened.last("other").await.unwrap(), Some(first));
}
