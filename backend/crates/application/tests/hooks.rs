mod support;

use git_compose_application::error::Error;
use git_compose_domain::deploy::Outcome;
use git_compose_domain::policy::Hook;
use support::*;

fn hook(service: &str, command: &str) -> Hook {
    Hook {
        service: service.into(),
        command: command.into(),
    }
}

fn world(pre: &[Hook], post: &[Hook]) -> World {
    let world = World::default();
    world.add_service("web", "services: {}");
    world.with(|s| {
        let options = s.options.entry("web".into()).or_default();
        options.pre_deploy = pre.to_vec();
        options.post_deploy = post.to_vec();
    });
    world
}

#[tokio::test]
async fn runs_the_pre_hook_before_the_deploy_and_the_post_hook_after() {
    let world = world(
        &[hook("app", "migrate --up")],
        &[hook("app", "sh -c 'warm up'")],
    );
    world.deployer().deploy("web").await.unwrap();
    let pre = world.position("hook app migrate --up");
    let up = world.position("up web");
    let post = world.position("hook app sh -c warm up");
    assert!(pre < up && up < post, "{:?}", world.events());
}

#[tokio::test]
async fn a_failing_pre_hook_stops_the_deploy() {
    let world = world(&[hook("app", "migrate")], &[hook("app", "after")]);
    world.with(|s| s.failing.push("hook app migrate".into()));
    let result = world.deployer().deploy("web").await;
    assert!(result.is_err());
    assert!(!world.happened("up web"));
    assert!(!world.happened("hook app after"));
    let record = world.with(|s| s.records.last().cloned().unwrap());
    assert_eq!(record.outcome, Outcome::Failed);
    assert!(record.output.contains("pre-deploy"), "{}", record.output);
}

#[tokio::test]
async fn a_failing_post_hook_fails_the_deploy() {
    let world = world(&[], &[hook("app", "after")]);
    world.with(|s| s.failing.push("hook app after".into()));
    assert!(world.deployer().deploy("web").await.is_err());
    assert!(world.happened("up web"));
    let record = world.with(|s| s.records.last().cloned().unwrap());
    assert_eq!(record.outcome, Outcome::Failed);
    assert!(record.output.contains("post-deploy"), "{}", record.output);
}

#[tokio::test]
async fn a_command_that_cannot_be_read_fails_before_anything_runs() {
    let world = world(&[hook("app", "echo 'oops")], &[]);
    let result = world.deployer().deploy("web").await;
    assert!(matches!(result, Err(Error::Invalid(_))));
    assert!(!world.happened("hook"));
    assert!(!world.happened("up web"));
}

#[tokio::test]
async fn a_service_without_hooks_runs_none() {
    let world = world(&[], &[]);
    world.deployer().deploy("web").await.unwrap();
    assert!(!world.happened("hook"));
}
