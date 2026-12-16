mod support;

use std::time::Duration;

use chrono::{DateTime, Utc};
use git_compose_application::error::Error;
use git_compose_application::ports::PendingRetry;
use git_compose_domain::deploy::{MAX_ATTEMPTS, Outcome, Trigger};
use support::*;

/// What the harness clock always says.
fn now() -> DateTime<Utc> {
    "2026-03-10T09:08:07Z".parse().unwrap()
}

fn after(seconds: i64) -> DateTime<Utc> {
    now() + chrono::Duration::seconds(seconds)
}

fn pending(service: &str, failures: u32, due: DateTime<Utc>) -> PendingRetry {
    PendingRetry {
        service: service.into(),
        failures,
        due,
        recreate: false,
    }
}

fn retries(world: &World) -> Vec<PendingRetry> {
    world.with(|s| s.retries.clone())
}

fn failing_web() -> World {
    let world = World::default();
    world.add_service("web", "image: nginx");
    world.with(|s| s.failing.push("up web".into()));
    world
}

#[tokio::test]
async fn a_failed_deploy_is_scheduled_for_a_retry() {
    let world = failing_web();
    world.deployer().deploy("web").await.unwrap_err();
    assert_eq!(retries(&world), [pending("web", 1, after(60))]);
}

#[tokio::test]
async fn the_wait_doubles_with_each_failure_in_a_row() {
    let world = failing_web();
    world.with(|s| s.retries.push(pending("web", 2, after(-1))));
    world.deployer().deploy("web").await.unwrap_err();
    assert_eq!(retries(&world), [pending("web", 3, after(240))]);
}

#[tokio::test]
async fn gives_up_after_the_last_attempt_and_says_so() {
    let world = failing_web();
    world.with(|s| s.retries.push(pending("web", MAX_ATTEMPTS - 1, after(-1))));
    world.deployer().deploy("web").await.unwrap_err();
    assert!(retries(&world).is_empty());
    assert!(world.happened("notify error: Deployment failed for `web`:\nup web failed"));
    let message = world
        .events()
        .into_iter()
        .find(|e| e.starts_with("notify error: Deployment failed"))
        .unwrap();
    assert!(message.contains("Giving up"), "{message}");
}

#[tokio::test]
async fn the_notification_says_when_it_will_try_again() {
    let world = failing_web();
    world.deployer().deploy("web").await.unwrap_err();
    let message = world
        .events()
        .into_iter()
        .find(|e| e.starts_with("notify error: Deployment failed"))
        .unwrap();
    assert!(message.contains("Will retry in 1 minute"), "{message}");
}

#[tokio::test]
async fn a_success_cancels_the_pending_retry() {
    let world = World::default();
    world.add_service("web", "image: nginx");
    world.with(|s| s.retries.push(pending("web", 2, after(500))));
    world.deployer().deploy("web").await.unwrap();
    assert!(retries(&world).is_empty());
}

#[tokio::test]
async fn a_deploy_refused_during_shutdown_neither_schedules_nor_cancels() {
    let world = World::default();
    world.add_service("web", "image: nginx");
    world.with(|s| s.retries.push(pending("web", 1, after(30))));
    let deployer = world.deployer();
    deployer.shutdown().await;
    deployer.deploy("web").await.unwrap_err();
    assert_eq!(retries(&world), [pending("web", 1, after(30))]);
}

#[tokio::test]
async fn a_retry_queue_that_cannot_be_written_does_not_change_the_result() {
    let world = failing_web();
    world.with(|s| s.failing.push("retry schedule".into()));
    let error = world.deployer().deploy("web").await.unwrap_err();
    assert_eq!(error, Error::External("up web failed".into()));
}

#[tokio::test]
async fn runs_the_retries_that_are_due_and_leaves_the_others() {
    let world = World::default();
    world.add_service("web", "image: nginx");
    world.add_service("later", "image: nginx");
    world.with(|s| {
        s.retries.push(pending("web", 1, after(-5)));
        s.retries.push(pending("later", 1, after(3600)));
    });
    world.synchronizer().retry_due().await.unwrap();
    assert!(world.happened("up web"));
    assert!(!world.happened("up later"));
    assert_eq!(retries(&world), [pending("later", 1, after(3600))]);
    let record = world.with(|s| s.records.clone());
    assert_eq!(record.len(), 1);
    assert_eq!(record[0].trigger, Trigger::Retry);
    assert_eq!(record[0].outcome, Outcome::Succeeded);
}

#[tokio::test]
async fn a_retry_that_fails_again_is_scheduled_further_out() {
    let world = failing_web();
    world.with(|s| s.retries.push(pending("web", 1, after(-5))));
    world.synchronizer().retry_due().await.unwrap();
    assert_eq!(retries(&world), [pending("web", 2, after(120))]);
}

#[tokio::test]
async fn a_service_that_no_longer_exists_is_dropped_from_the_queue() {
    let world = World::default();
    world.with(|s| s.retries.push(pending("gone", 1, after(-5))));
    world.synchronizer().retry_due().await.unwrap();
    assert!(retries(&world).is_empty());
}

#[tokio::test]
async fn nothing_is_retried_once_the_agent_is_shutting_down() {
    let world = World::default();
    world.add_service("web", "image: nginx");
    world.add_service("api", "image: nginx");
    world.with(|s| {
        s.retries.push(pending("web", 1, after(-5)));
        s.retries.push(pending("api", 1, after(-5)));
    });
    let deployer = world.deployer();
    let sync = world.synchronizer_for(deployer.clone());
    deployer.shutdown().await;
    sync.retry_due().await.unwrap();
    assert!(!world.happened("up "));
    // They stay queued for the next start.
    assert_eq!(retries(&world).len(), 2);
}

#[tokio::test]
async fn says_how_long_until_the_next_retry() {
    let world = World::default();
    let sync = world.synchronizer();
    assert_eq!(sync.until_next_retry().await.unwrap(), None);
    world.with(|s| s.retries.push(pending("web", 1, after(90))));
    assert_eq!(
        sync.until_next_retry().await.unwrap(),
        Some(Duration::from_secs(90))
    );
    world.with(|s| s.retries.push(pending("api", 1, after(-10))));
    assert_eq!(sync.until_next_retry().await.unwrap(), Some(Duration::ZERO));
}

fn recreating(mut retry: PendingRetry) -> PendingRetry {
    retry.recreate = true;
    retry
}

#[tokio::test]
async fn a_failed_recreate_is_retried_as_a_recreate() {
    let world = failing_web();
    world
        .deployer()
        .deploy_with("web", Trigger::Sync, true)
        .await
        .unwrap_err();
    assert_eq!(retries(&world), [recreating(pending("web", 1, after(60)))]);
}

#[tokio::test]
async fn the_recreate_survives_a_later_failure_that_did_not_ask_for_it() {
    let world = failing_web();
    world.with(|s| s.retries.push(recreating(pending("web", 1, after(-1)))));
    world.deployer().deploy("web").await.unwrap_err();
    assert_eq!(retries(&world), [recreating(pending("web", 2, after(120)))]);
}

#[tokio::test]
async fn any_deploy_honours_a_recreate_that_is_still_owed() {
    let world = World::default();
    world.add_service("web", "image: nginx");
    world.with(|s| s.retries.push(recreating(pending("web", 1, after(500)))));
    world.deployer().deploy("web").await.unwrap();
    assert_eq!(world.with(|s| s.recreated.clone()), [true]);
    assert!(retries(&world).is_empty());
}

#[tokio::test]
async fn the_retry_of_a_recreate_recreates() {
    let world = World::default();
    world.add_service("web", "image: nginx");
    world.with(|s| s.retries.push(recreating(pending("web", 1, after(-5)))));
    world.synchronizer().retry_due().await.unwrap();
    assert_eq!(world.with(|s| s.recreated.clone()), [true]);
}

#[tokio::test]
async fn a_plain_deploy_does_not_recreate() {
    let world = World::default();
    world.add_service("web", "image: nginx");
    world.deployer().deploy("web").await.unwrap();
    assert_eq!(world.with(|s| s.recreated.clone()), [false]);
}
