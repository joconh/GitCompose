use git_compose_adapters::store::SqliteStore;
use git_compose_application::ports::UserStops;

#[tokio::test]
async fn remembers_stops_across_a_restart_until_cleared() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.db");
    {
        let store = SqliteStore::open(&path, 50).unwrap();
        store.mark("abc").await.unwrap();
        // Stopping twice is not an error.
        store.mark("abc").await.unwrap();
        store.mark("def").await.unwrap();
    }
    let store = SqliteStore::open(&path, 50).unwrap();
    let stopped = store.stopped().await.unwrap();
    assert_eq!(stopped.len(), 2);
    assert!(stopped.contains("abc"));
    store.clear("abc").await.unwrap();
    store.clear("never-stopped").await.unwrap();
    assert_eq!(store.stopped().await.unwrap().len(), 1);
}

#[tokio::test]
async fn lists_the_deployed_services_and_forgets_one() {
    use git_compose_application::ports::{DeployedCompose, DeployedComposes};
    let dir = tempfile::tempdir().unwrap();
    let store = SqliteStore::open(&dir.path().join("state.db"), 50).unwrap();
    let compose = |content: &str| DeployedCompose {
        commit: "abc".into(),
        content: content.into(),
    };
    store.save("web", &compose("w")).await.unwrap();
    store.save("api", &compose("a")).await.unwrap();
    assert_eq!(store.names().await.unwrap(), ["api", "web"]);
    store.forget("api").await.unwrap();
    store.forget("never-deployed").await.unwrap();
    assert_eq!(store.names().await.unwrap(), ["web"]);
    assert_eq!(store.last("api").await.unwrap(), None);
}

#[tokio::test]
async fn keeps_a_pause_until_resumed() {
    use git_compose_application::ports::{Pause, Pauses};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.db");
    let pause = |commit: &str| Pause {
        service: "web".into(),
        commit: commit.into(),
        since: "2026-03-10T09:00:00.250Z".parse().unwrap(),
    };
    {
        let store = SqliteStore::open(&path, 50).unwrap();
        assert_eq!(store.get("web").await.unwrap(), None);
        store.pause(&pause("c1")).await.unwrap();
        // Rolling back again replaces the pause.
        store.pause(&pause("c0")).await.unwrap();
    }
    let store = SqliteStore::open(&path, 50).unwrap();
    assert_eq!(store.get("web").await.unwrap(), Some(pause("c0")));
    store.resume("web").await.unwrap();
    store.resume("web").await.unwrap();
    assert_eq!(store.get("web").await.unwrap(), None);
}

#[tokio::test]
async fn keeps_the_runs_of_actions_newest_first_and_trims_them() {
    use git_compose_application::ports::ActionLog;
    use git_compose_domain::actions::{ActionRun, Outcome};
    let dir = tempfile::tempdir().unwrap();
    let store = SqliteStore::open(&dir.path().join("state.db"), 2).unwrap();
    let run = |service: &str, action: &str| ActionRun {
        service: service.into(),
        action: action.into(),
        started_at: "2026-03-10T09:08:07Z".parse().unwrap(),
        finished_at: "2026-03-10T09:08:09Z".parse().unwrap(),
        outcome: Outcome::Failed,
        output: "boom".into(),
    };
    for action in ["a", "b", "c"] {
        store.record(&run("db", action)).await.unwrap();
    }
    store.record(&run("web", "x")).await.unwrap();
    let recent = ActionLog::recent(&store, "db", 10).await.unwrap();
    let names: Vec<_> = recent.iter().map(|r| r.action.as_str()).collect();
    assert_eq!(names, ["c", "b"]);
    assert_eq!(recent[0].outcome, Outcome::Failed);
    assert_eq!(recent[0].output, "boom");
    assert_eq!(ActionLog::recent(&store, "web", 10).await.unwrap().len(), 1);
}

#[tokio::test]
async fn a_backup_taken_while_the_store_is_open_holds_its_data() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state.db");
    let copy = dir.path().join("copy.db");
    let store = SqliteStore::open(&path, 50).unwrap();
    store.mark("abc").await.unwrap();

    // The store is still open, so recent writes may sit in the -wal file.
    SqliteStore::backup(&path, &copy).unwrap();
    assert_eq!(
        std::fs::metadata(&copy).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let restored = SqliteStore::open(&copy, 50).unwrap();
    assert!(restored.stopped().await.unwrap().contains("abc"));

    // It never overwrites, and a missing database is reported.
    assert!(SqliteStore::backup(&path, &copy).is_err());
    assert!(SqliteStore::backup(&dir.path().join("none.db"), &dir.path().join("x.db")).is_err());
}
