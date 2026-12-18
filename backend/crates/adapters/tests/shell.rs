use std::time::Duration;

use git_compose_adapters::shell::ShellRunner;
use git_compose_application::ports::CommandRunner;

#[tokio::test]
async fn runs_in_the_service_directory_and_captures_both_streams() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("db")).unwrap();
    std::fs::write(dir.path().join("db/marker"), "").unwrap();
    let run = ShellRunner::new(dir.path())
        .run("db", "ls marker && echo out | cat && echo err >&2")
        .await
        .unwrap();
    assert_eq!(run.failure, None);
    assert!(run.output.contains("marker"), "{}", run.output);
    assert!(run.output.contains("out"));
    assert!(run.output.contains("err"));
}

#[tokio::test]
async fn reports_a_failing_command() {
    let dir = tempfile::tempdir().unwrap();
    let run = ShellRunner::new(dir.path())
        .run("", "echo nope; exit 3")
        .await
        .unwrap();
    assert!(run.failure.unwrap().contains("exit status: 3"));
    assert!(run.output.contains("nope"));
}

#[tokio::test]
async fn gives_no_input_to_the_command() {
    let dir = tempfile::tempdir().unwrap();
    let run = ShellRunner::new(dir.path()).run("", "cat").await.unwrap();
    assert_eq!(run.failure, None);
}

#[tokio::test]
async fn stops_a_command_that_takes_too_long() {
    let dir = tempfile::tempdir().unwrap();
    let run = ShellRunner::new(dir.path())
        .with_timeout(Duration::from_millis(100))
        .run("", "sleep 30")
        .await
        .unwrap();
    assert!(run.failure.unwrap().contains("took longer"));
}
