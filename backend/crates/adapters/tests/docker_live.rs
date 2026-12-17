//! Against a real Docker daemon: `cargo test -- --ignored`.
//! Creates only `gc-test-*` resources. Never prunes.
use std::fs;
use std::time::Duration;

use futures::StreamExt;
use git_compose_adapters::docker::DockerEngine;
use git_compose_application::ports::*;

fn engine() -> DockerEngine {
    DockerEngine::connect().unwrap()
}

fn exec(container: &str, script: &str) -> Exec {
    Exec {
        container: container.into(),
        argv: vec!["sh".into(), "-c".into(), script.into()],
        env: vec![("GREETING".into(), "hi".into())],
    }
}

async fn sleeper(engine: &DockerEngine, name: &str) {
    engine.discard(name).await.unwrap();
    engine
        .run(&ContainerSpec {
            name: name.into(),
            image: "postgres:17-alpine".into(),
            env: vec![("POSTGRES_PASSWORD".into(), "x".into())],
            mounts: vec![],
            network: None,
        })
        .await
        .unwrap();
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn manages_directories_on_the_host() {
    let engine = engine();
    let dir = tempfile::Builder::new()
        .prefix("gc-test-")
        .tempdir()
        .unwrap();
    let parent = dir.path().canonicalize().unwrap();
    let parent = parent.to_str().unwrap();

    engine.create_empty(parent, "data").await.unwrap();
    fs::write(dir.path().join("data/file"), "x").unwrap();
    engine
        .rename(parent, "data", "data_bkp_20260101000000")
        .await
        .unwrap();
    engine.create_empty(parent, "data").await.unwrap();
    // Never move one directory inside another.
    assert!(
        engine
            .rename(parent, "data_bkp_20260101000000", "data")
            .await
            .is_err()
    );

    let listed = engine.list(parent).await.unwrap();
    assert_eq!(listed.len(), 1, "{listed:?}");
    assert_eq!(listed[0].name, "data_bkp_20260101000000");
    assert!(!listed[0].size.is_empty());

    let mut names = engine.names(parent).await.unwrap();
    names.sort();
    assert_eq!(names, ["data", "data_bkp_20260101000000"]);
    fs::write(dir.path().join("data/big"), vec![0u8; 256 * 1024]).unwrap();
    let space = engine.usage(parent, "data").await.unwrap();
    assert!(space.used_kib >= 256, "{space:?}");
    assert!(space.free_kib > 0, "{space:?}");

    for bad in ["..", ".", "a/b", ""] {
        assert!(engine.remove(parent, bad).await.is_err(), "{bad:?}");
    }
    engine
        .remove(parent, "data_bkp_20260101000000")
        .await
        .unwrap();
    assert!(!dir.path().join("data_bkp_20260101000000").exists());
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn executes_pipes_and_streams() {
    let engine = engine();
    let (a, b) = ("gc-test-pipe-a", "gc-test-pipe-b");
    sleeper(&engine, a).await;
    sleeper(&engine, b).await;

    let output = engine
        .exec(&exec(a, "echo $GREETING >&2; exit 3"))
        .await
        .unwrap();
    assert_eq!((output.exit_code, output.stderr.trim()), (3, "hi"));

    // Several megabytes arrive intact.
    let produce = "seq 1 600000";
    let output = engine
        .pipe(
            &exec(a, produce),
            &exec(b, "cat > /tmp/copy; wc -c < /tmp/copy >&2"),
        )
        .await
        .unwrap();
    let expected: usize = (1..=600000).map(|n: u32| n.to_string().len() + 1).sum();
    assert_eq!(output.exit_code, 0);
    assert_eq!(output.stderr.trim(), expected.to_string());

    // A failing producer is an error even if the consumer is happy.
    assert!(
        engine
            .pipe(&exec(a, "exit 1"), &exec(b, "cat"))
            .await
            .is_err()
    );

    engine.perform(a, ContainerAction::Restart).await.unwrap();
    engine.perform(a, ContainerAction::Stop).await.unwrap();
    engine.perform(a, ContainerAction::Stop).await.unwrap();
    engine.perform(a, ContainerAction::Start).await.unwrap();

    let mut logs = engine.logs(b).await.unwrap();
    let first = tokio::time::timeout(Duration::from_secs(30), logs.next()).await;
    assert!(!first.unwrap().unwrap().unwrap().is_empty());
    let mut stats = engine.stats(b).await.unwrap();
    assert!(stats.next().await.unwrap().unwrap().memory > 0);
    assert!(engine.logs("gc-test-missing").await.is_err());

    engine.disk_usage().await.unwrap();
    engine.discard(a).await.unwrap();
    engine.discard(b).await.unwrap();
    engine.discard(b).await.unwrap();
}
