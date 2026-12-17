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
