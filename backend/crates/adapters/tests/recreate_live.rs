//! Why `--force-recreate` exists: `cargo test -- --ignored`.
//! Creates only `gc-test-*` resources.
use std::fs;
use std::process::Command;

use git_compose_adapters::compose::ComposeCli;
use git_compose_application::ports::{ComposeRunner, ServiceDefinition};

const PROJECT: &str = "gc-test-recreate";
const CONTAINER: &str = "gc-test-recreate-app";

const COMPOSE: &str = r#"services:
  app:
    image: alpine:3.20
    container_name: gc-test-recreate-app
    command: ["sleep", "600"]
    volumes:
      - ./app.conf:/etc/app.conf:ro
"#;

struct Cleanup;

impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = Command::new("docker")
            .args(["rm", "-fv", CONTAINER])
            .output();
        let _ = Command::new("docker")
            .args(["network", "rm", "gc-test-recreate_default"])
            .output();
    }
}

fn docker(args: &[&str]) -> String {
    let output = Command::new("docker").args(args).output().unwrap();
    assert!(output.status.success(), "docker {args:?}: {output:?}");
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

fn container_id() -> String {
    docker(&["inspect", "--format", "{{.Id}}", CONTAINER])
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn only_a_forced_recreate_applies_a_changed_mounted_file() {
    let _cleanup = Cleanup;
    let dir = tempfile::Builder::new()
        .prefix("gc-test-")
        .tempdir()
        .unwrap();
    let root = dir.path().canonicalize().unwrap().join(PROJECT);
    fs::create_dir_all(&root).unwrap();
    let file = root.join("docker-compose.yml");
    fs::write(&file, COMPOSE).unwrap();
    // As a `git pull` does: the old file is replaced, not rewritten in place.
    let write_conf = |content: &str| {
        let next = root.join("app.conf.new");
        fs::write(&next, content).unwrap();
        fs::rename(&next, root.join("app.conf")).unwrap();
    };
    let service = ServiceDefinition {
        name: PROJECT.into(),
        directory: PROJECT.into(),
        compose_path: file.to_str().unwrap().into(),
    };
    let compose = ComposeCli::new("docker");

    write_conf("one");
    let run = compose.up(&service, None, false).await.unwrap();
    assert_eq!(run.failure, None, "{}", run.output);
    let first = container_id();

    write_conf("two");
    let run = compose.up(&service, None, false).await.unwrap();
    assert_eq!(run.failure, None, "{}", run.output);
    assert_eq!(
        container_id(),
        first,
        "a plain `up` leaves the container alone"
    );
    // On Linux a mounted file stays the old inode once it is replaced. Docker
    // Desktop shares by path instead, and shows the new content at once.
    if cfg!(target_os = "linux") {
        assert_eq!(
            docker(&["exec", CONTAINER, "cat", "/etc/app.conf"]),
            "one",
            "so the container still sees the old file"
        );
    }

    let run = compose.up(&service, None, true).await.unwrap();
    assert_eq!(run.failure, None, "{}", run.output);
    assert_ne!(container_id(), first, "a forced `up` replaces it");
    assert_eq!(docker(&["exec", CONTAINER, "cat", "/etc/app.conf"]), "two");
}
