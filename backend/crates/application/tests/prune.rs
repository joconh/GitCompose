mod support;

use git_compose_application::ports::PendingRetry;
use git_compose_domain::policy::ServiceOptions;
use support::*;

/// "old" was deployed, then its directory was deleted from Git. "web" is still
/// there.
fn after_deleting_old(prune: bool) -> World {
    let world = World::default();
    world.add_service("web", "services: {}");
    world.deployed_service("web", "web file");
    world.deployed_service("old", "old file");
    world.with(|s| {
        s.content_options.insert(
            "old file".into(),
            ServiceOptions {
                prune,
                ..Default::default()
            },
        );
    });
    world
}

#[tokio::test]
async fn takes_down_a_deleted_service_that_asked_for_it() {
    let world = after_deleting_old(true);
    assert_eq!(world.pruner().prune().await.unwrap(), ["old"]);
    assert!(world.happened("down old"));
    assert!(!world.happened("down web"));
    assert!(world.happened("notify ok: old was removed from Git; its containers are down"));
    // It is not asked again.
    assert!(world.pruner().prune().await.unwrap().is_empty());
    assert_eq!(
        world.events().iter().filter(|e| *e == "down old").count(),
        1
    );
}

#[tokio::test]
async fn leaves_a_deleted_service_that_did_not_ask_and_says_so_once() {
    let world = after_deleting_old(false);
    assert!(world.pruner().prune().await.unwrap().is_empty());
    assert!(!world.happened("down"));
    assert!(world.happened("notify ok: old was removed from Git, but its containers still run"));
    world.pruner().prune().await.unwrap();
    let said = world
        .events()
        .iter()
        .filter(|e| e.contains("old was removed"))
        .count();
    assert_eq!(said, 1);
}

#[tokio::test]
async fn a_failed_down_is_reported_and_tried_again_next_time() {
    let world = after_deleting_old(true);
    world.with(|s| s.failing.push("down old".into()));
    assert!(world.pruner().prune().await.unwrap().is_empty());
    assert!(world.happened("notify error: old was removed from Git"));
    world.with(|s| s.failing.clear());
    assert_eq!(world.pruner().prune().await.unwrap(), ["old"]);
}

#[tokio::test]
async fn touches_nothing_when_the_commit_cannot_be_read() {
    let world = after_deleting_old(true);
    world.with(|s| s.head_fails = true);
    assert!(world.pruner().prune().await.is_err());
    assert!(!world.happened("down"));
}

#[tokio::test]
async fn forgets_the_retry_of_a_deleted_service() {
    let world = after_deleting_old(true);
    world.with(|s| {
        s.retries.push(PendingRetry {
            service: "old".into(),
            failures: 1,
            due: "2026-03-10T09:00:00Z".parse().unwrap(),
            recreate: false,
        })
    });
    world.pruner().prune().await.unwrap();
    assert!(world.with(|s| s.retries.is_empty()));
}

#[tokio::test]
async fn does_nothing_when_every_deployed_service_is_still_in_git() {
    let world = World::default();
    world.add_service("web", "services: {}");
    world.deployed_service("web", "web file");
    assert!(world.pruner().prune().await.unwrap().is_empty());
    assert!(!world.happened("down"));
}
