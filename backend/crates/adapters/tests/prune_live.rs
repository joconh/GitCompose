//! `compose down` by project name works with no compose file, and keeps the
//! volumes: `cargo test -- --ignored`. Creates only `gc-test-*` resources.
use std::fs;
use std::process::Command;

use git_compose_adapters::compose::ComposeCli;
use git_compose_application::ports::{ComposeRunner, ServiceDefinition};

const PROJECT: &str = "gc-test-prune";
const CONTAINER: &str = "gc-test-prune-app";
const VOLUME: &str = "gc-test-prune_data";

struct Cleanup;

impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = Command::new("docker")
            .args(["rm", "-fv", CONTAINER])
            .output();
        let _ = Command::new("docker")
            .args(["volume", "rm", "-f", VOLUME])
            .output();
        let _ = Command::new("docker")
            .args(["network", "rm", "gc-test-prune_default"])
            .output();
    }
}

fn exists(kind: &str, name: &str) -> bool {
    Command::new("docker")
        .args([kind, "inspect", name])
        .output()
        .unwrap()
        .status
        .success()
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn down_removes_the_containers_without_a_file_and_keeps_the_volume() {
    let _cleanup = Cleanup;
    let dir = tempfile::Builder::new()
        .prefix("gc-test-")
        .tempdir()
        .unwrap();
    let root = dir.path().canonicalize().unwrap().join(PROJECT);
    fs::create_dir_all(&root).unwrap();
    let file = root.join("docker-compose.yml");
    fs::write(
        &file,
        format!(
            "services:\n  app:\n    image: alpine:3.20\n    container_name: {CONTAINER}\n    \
             command: [\"sleep\", \"600\"]\n    volumes:\n      - data:/data\nvolumes:\n  data:\n"
        ),
    )
    .unwrap();
    let service = ServiceDefinition {
        name: PROJECT.into(),
        directory: PROJECT.into(),
        compose_path: file.to_str().unwrap().into(),
    };
    let compose = ComposeCli::new("docker");
    let run = compose.up(&service, None, false).await.unwrap();
    assert_eq!(run.failure, None, "{}", run.output);
    assert!(exists("container", CONTAINER));

    // The directory is gone, as after a delete in Git.
    fs::remove_dir_all(&root).unwrap();
    let run = compose.down(PROJECT).await.unwrap();
    assert_eq!(run.failure, None, "{}", run.output);
    assert!(!exists("container", CONTAINER));
    assert!(exists("volume", VOLUME), "the volume must survive");
}
