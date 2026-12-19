mod support;

use git_compose_application::ports::{ContainerAction, RuntimeContainer};
use git_compose_domain::deploy::{Outcome, Trigger};
use git_compose_domain::policy::SyncPolicy;
use support::*;

fn running(service: &str, hash: &str) -> RuntimeContainer {
    let mut c = container(&format!("web-{service}"), "web", "running");
    c.labels
        .insert("com.docker.compose.service".into(), service.into());
    c.labels
        .insert("com.docker.compose.config-hash".into(), hash.into());
    c
}

/// A service that asked for self-heal, whose container runs an old config.
fn drifted() -> World {
    let world = World::default();
    world.add_service("web", "services: {}");
    world.with(|s| {
        s.options.entry("web".into()).or_default().self_heal = true;
        s.hashes.insert("app".into(), "new".into());
        s.containers.push(running("app", "old"));
    });
    world
}

#[tokio::test]
async fn redeploys_a_service_that_drifted() {
    let world = drifted();
    let healed = world.healer().heal().await.unwrap();
    assert_eq!(healed, ["web"]);
    assert!(world.happened("up web"));
    assert!(world.with(|s| s.records.iter().any(|r| r.trigger == Trigger::Heal)));
    assert!(world.happened("notify ok: web drifted from Git; redeployed it."));
}

#[tokio::test]
async fn leaves_alone_a_service_that_did_not_ask() {
    let world = drifted();
    world.with(|s| s.options.get_mut("web").unwrap().self_heal = false);
    assert!(world.healer().heal().await.unwrap().is_empty());
    assert!(!world.happened("up web"));
}

#[tokio::test]
async fn never_overrides_a_manual_service() {
    let world = drifted();
    world.with(|s| s.options.get_mut("web").unwrap().sync = SyncPolicy::Manual);
    assert!(world.healer().heal().await.unwrap().is_empty());
    assert!(!world.happened("up web"));
}

#[tokio::test]
async fn leaves_alone_a_service_that_matches_git() {
    let world = drifted();
    world.with(|s| s.containers = vec![running("app", "new")]);
    assert!(world.healer().heal().await.unwrap().is_empty());
}

#[tokio::test]
async fn a_failed_heal_is_not_repeated_on_every_pass() {
    let world = drifted();
    world.with(|s| s.failing.push("up web".into()));
    let healer = world.healer();
    healer.heal().await.unwrap();
    healer.heal().await.unwrap();
    let ups = world
        .events()
        .iter()
        .filter(|e| e.starts_with("up web"))
        .count();
    assert_eq!(ups, 1, "the retry queue owns it from here");
    assert!(world.with(|s| s.records.iter().all(|r| r.outcome == Outcome::Failed)));
}

#[tokio::test]
async fn respects_a_container_the_user_stopped() {
    let world = drifted();
    let stopped = world.with(|s| {
        s.containers[0].snapshot.state = "exited".into();
        s.containers[0].id.clone()
    });
    world.with(|s| s.user_stops.insert(stopped));
    assert!(world.healer().heal().await.unwrap().is_empty());
    assert!(!world.happened("up web"));
}

#[tokio::test]
async fn respects_a_stop_recorded_with_the_short_id_the_dashboard_sends() {
    let world = drifted();
    world.with(|s| {
        s.containers[0].snapshot.state = "exited".into();
        s.containers[0].id = "0123456789abcdef".repeat(4);
        s.user_stops.insert("0123456789ab".into());
    });
    assert!(world.healer().heal().await.unwrap().is_empty());
    assert!(!world.happened("up web"));
}

#[tokio::test]
async fn leaves_alone_a_one_shot_container_that_finished_cleanly() {
    let world = drifted();
    world.with(|s| {
        s.containers = vec![running("app", "new")];
        s.containers[0].snapshot.state = "exited".into();
        s.containers[0].snapshot.exit_code = Some(0);
    });
    assert!(world.healer().heal().await.unwrap().is_empty());
    assert!(!world.happened("up web"));
}

#[tokio::test]
async fn heals_a_one_shot_container_that_failed_or_has_old_configuration() {
    let world = drifted();
    world.with(|s| {
        s.containers = vec![running("app", "new")];
        s.containers[0].snapshot.state = "exited".into();
        s.containers[0].snapshot.exit_code = Some(1);
    });
    assert_eq!(world.healer().heal().await.unwrap(), ["web"]);

    let world = drifted();
    world.with(|s| {
        s.containers[0].snapshot.state = "exited".into();
        s.containers[0].snapshot.exit_code = Some(0);
    });
    assert_eq!(world.healer().heal().await.unwrap(), ["web"]);
}

#[tokio::test]
async fn heals_a_container_that_stopped_by_itself() {
    let world = drifted();
    world.with(|s| s.containers[0].snapshot.state = "exited".into());
    assert_eq!(world.healer().heal().await.unwrap(), ["web"]);
}

#[tokio::test]
async fn stopping_from_the_dashboard_is_remembered_and_starting_forgets_it() {
    let world = World::default();
    let operator = world.operator();
    operator
        .act("web-app0123456789abcdef", ContainerAction::Stop)
        .await
        .unwrap();
    assert!(world.with(|s| s.user_stops.contains("web-app0123456789abcdef")));
    assert!(world.happened("Stop web-app"));
    operator
        .act("web-app0123456789abcdef", ContainerAction::Start)
        .await
        .unwrap();
    assert!(world.with(|s| s.user_stops.is_empty()));
}

#[tokio::test]
async fn a_failed_stop_is_not_remembered() {
    let world = World::default();
    world.with(|s| s.failing.push("Stop".into()));
    let result = world
        .operator()
        .act("web-app0123456789abcdef", ContainerAction::Stop)
        .await;
    assert!(result.is_err());
    assert!(world.with(|s| s.user_stops.is_empty()));
}
