//! The hash `config --hash` gives equals the label Compose put on the
//! container: `cargo test -- --ignored`. Creates only `gc-test-*` resources.
use std::fs;
use std::process::Command;

use git_compose_adapters::compose::ComposeCli;
use git_compose_application::ports::{ComposeRunner, ServiceDefinition};

const PROJECT: &str = "gc-test-drift";
const CONTAINER: &str = "gc-test-drift-app";

fn compose_file(value: &str) -> String {
    format!(
        "services:\n  app:\n    image: alpine:3.20\n    container_name: {CONTAINER}\n    \
         command: [\"sleep\", \"600\"]\n    environment:\n      A: \"{value}\"\n"
    )
}

struct Cleanup;

impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = Command::new("docker")
            .args(["rm", "-fv", CONTAINER])
            .output();
        let _ = Command::new("docker")
            .args(["network", "rm", "gc-test-drift_default"])
            .output();
    }
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_wanted_hash_is_the_containers_label_until_the_file_changes() {
    let _cleanup = Cleanup;
    let dir = tempfile::Builder::new()
        .prefix("gc-test-")
        .tempdir()
        .unwrap();
    let root = dir.path().canonicalize().unwrap().join(PROJECT);
    fs::create_dir_all(&root).unwrap();
    let file = root.join("docker-compose.yml");
    fs::write(&file, compose_file("one")).unwrap();
    let service = ServiceDefinition {
        name: PROJECT.into(),
        directory: PROJECT.into(),
        compose_path: file.to_str().unwrap().into(),
    };
    let compose = ComposeCli::new("docker");

    let run = compose.up(&service, None, false).await.unwrap();
    assert_eq!(run.failure, None, "{}", run.output);
    let label = || {
        let output = Command::new("docker")
            .args([
                "inspect",
                "--format",
                r#"{{index .Config.Labels "com.docker.compose.config-hash"}}"#,
                CONTAINER,
            ])
            .output()
            .unwrap();
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    };

    let wanted = compose.config_hashes(&service, None).await.unwrap();
    assert_eq!(wanted["app"], label());

    fs::write(&file, compose_file("two")).unwrap();
    let changed = compose.config_hashes(&service, None).await.unwrap();
    assert_ne!(changed["app"], label(), "an edit must show as drift");
}
