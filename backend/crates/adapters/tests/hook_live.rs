//! A hook runs in a fresh container of a compose service and leaves nothing
//! behind: `cargo test -- --ignored`. Creates only `gc-test-*` resources.
use std::fs;
use std::process::Command;

use git_compose_adapters::compose::ComposeCli;
use git_compose_application::ports::{ComposeRunner, ServiceDefinition};

const PROJECT: &str = "gc-test-hook";

struct Cleanup;

impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = Command::new("docker")
            .args(["network", "rm", "gc-test-hook_default"])
            .output();
    }
}

fn words(command: &[&str]) -> Vec<String> {
    command.iter().map(|s| s.to_string()).collect()
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn runs_a_command_in_the_service_and_reports_its_failure() {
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
        "services:\n  app:\n    image: alpine:3.20\n    environment:\n      GREETING: hello\n",
    )
    .unwrap();
    let service = ServiceDefinition {
        name: PROJECT.into(),
        directory: PROJECT.into(),
        compose_path: file.to_str().unwrap().into(),
    };
    let compose = ComposeCli::new("docker");

    let run = compose
        .run_hook(
            &service,
            None,
            "app",
            &words(&["sh", "-c", "echo $GREETING world"]),
        )
        .await
        .unwrap();
    assert_eq!(run.failure, None, "{}", run.output);
    assert!(run.output.contains("hello world"), "{}", run.output);

    let run = compose
        .run_hook(
            &service,
            None,
            "app",
            &words(&["sh", "-c", "echo broken; exit 3"]),
        )
        .await
        .unwrap();
    assert!(run.failure.is_some());
    assert!(run.output.contains("broken"));

    let left = Command::new("docker")
        .args([
            "ps",
            "-aq",
            "--filter",
            &format!("label=com.docker.compose.project={PROJECT}"),
        ])
        .output()
        .unwrap();
    assert!(left.stdout.is_empty(), "hook containers must be removed");
}
