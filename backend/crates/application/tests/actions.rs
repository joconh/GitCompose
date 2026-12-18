mod support;

use git_compose_application::error::Error;
use git_compose_domain::actions::{Action, Outcome};
use support::World;

fn action(name: &str, command: &str) -> Action {
    Action::new(Some(name), None, None, Some(command), false, None).unwrap()
}

fn world() -> World {
    let world = World::default();
    world.add_service("db", "services: {}");
    world.with(|s| {
        s.actions.insert(
            "db".into(),
            vec![action("Vacuum", "psql -c vacuum"), action("Other", "true")],
        )
    });
    world
}

#[tokio::test]
async fn lists_the_actions_of_a_service() {
    let names: Vec<_> = world()
        .actions()
        .list("db")
        .await
        .unwrap()
        .into_iter()
        .map(|a| a.name)
        .collect();
    assert_eq!(names, ["Vacuum", "Other"]);
}

#[tokio::test]
async fn an_unknown_service_or_action_is_not_found() {
    let world = world();
    assert!(matches!(
        world.actions().list("nope").await,
        Err(Error::NotFound(_))
    ));
    assert!(matches!(
        world.actions().run("db", "Nope").await,
        Err(Error::NotFound(_))
    ));
    assert!(!world.happened("command"));
}

#[tokio::test]
async fn runs_the_command_from_the_file_in_the_service_directory() {
    let world = world();
    world.with(|s| s.command_output = "VACUUM\n".into());
    let run = world.actions().run("db", "Vacuum").await.unwrap();
    assert!(world.happened("command db psql -c vacuum"));
    assert_eq!(run.outcome, Outcome::Succeeded);
    assert_eq!(run.output, "VACUUM");
    assert_eq!(run.action, "Vacuum");
}

#[tokio::test]
async fn a_failing_command_is_a_failed_run_with_the_reason_last() {
    let world = world();
    world.with(|s| {
        s.command_output = "boom".into();
        s.command_failure = Some("exited with status 3".into());
    });
    let run = world.actions().run("db", "Vacuum").await.unwrap();
    assert_eq!(run.outcome, Outcome::Failed);
    assert!(
        run.output.ends_with("exited with status 3"),
        "{}",
        run.output
    );
}

#[tokio::test]
async fn a_command_that_cannot_start_is_a_failed_run_too() {
    let world = world();
    world.with(|s| s.failing.push("command db".into()));
    let run = world.actions().run("db", "Vacuum").await.unwrap();
    assert_eq!(run.outcome, Outcome::Failed);
}

#[tokio::test]
async fn keeps_a_history_newest_first() {
    let world = world();
    let actions = world.actions();
    actions.run("db", "Vacuum").await.unwrap();
    actions.run("db", "Other").await.unwrap();
    let names: Vec<_> = actions
        .history("db")
        .await
        .unwrap()
        .into_iter()
        .map(|r| r.action)
        .collect();
    assert_eq!(names, ["Other", "Vacuum"]);
}

#[tokio::test]
async fn long_output_is_cut_to_its_tail() {
    let world = world();
    world.with(|s| s.command_output = "x".repeat(100_000));
    let run = world.actions().run("db", "Vacuum").await.unwrap();
    assert!(run.output.len() < 20_000);
}
