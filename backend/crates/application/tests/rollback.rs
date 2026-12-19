mod support;

use git_compose_application::error::Error;
use git_compose_application::ports::{Pause, PendingRetry};
use git_compose_domain::deploy::{DeployRecord, Outcome, Trigger};
use support::*;

fn deploy_at(world: &World, commit: &str, outcome: Outcome) {
    let at = "2026-03-10T09:00:00Z".parse().unwrap();
    world.with(|s| {
        s.records.push(DeployRecord {
            service: "web".into(),
            commit: commit.into(),
            trigger: Trigger::Sync,
            started_at: at,
            finished_at: at,
            outcome,
            output: String::new(),
        })
    });
}

/// "web" went out at c1, then at c2; Git is now at c3.
fn world() -> World {
    let world = World::default();
    world.add_service("web", "services: {}");
    deploy_at(&world, "c1", Outcome::Succeeded);
    deploy_at(&world, "c2", Outcome::Succeeded);
    world.with(|s| s.head = "c3".into());
    world
}

fn paused(world: &World) -> Option<Pause> {
    world.with(|s| s.pauses.get("web").cloned())
}

#[tokio::test]
async fn deploys_the_files_of_the_earlier_commit_and_pauses_the_service() {
    let world = world();
    world.rollbacks().rollback("web", "c1").await.unwrap();
    assert!(world.happened("export c1 web /snapshots/web"));
    assert_eq!(
        world.with(|s| s.up_from.clone()),
        ["/snapshots/web/docker-compose.yml"]
    );
    assert_eq!(paused(&world).unwrap().commit, "c1");
    let last = world.with(|s| s.records.last().cloned().unwrap());
    assert_eq!(
        (last.trigger, last.commit.as_str()),
        (Trigger::Rollback, "c1")
    );
    assert_eq!(last.outcome, Outcome::Succeeded);
}

#[tokio::test]
async fn the_diff_is_against_the_rolled_back_file_at_its_commit() {
    let world = world();
    world.rollbacks().rollback("web", "c1").await.unwrap();
    let kept = world.with(|s| s.deployed["web"].clone());
    assert_eq!(kept.commit, "c1");
}

#[tokio::test]
async fn refuses_a_commit_that_never_went_out_successfully() {
    let world = world();
    deploy_at(&world, "bad", Outcome::Failed);
    for commit in ["bad", "unknown", ""] {
        let result = world.rollbacks().rollback("web", commit).await;
        assert!(matches!(result, Err(Error::Invalid(_))), "{commit:?}");
    }
    assert!(!world.happened("export"));
    assert!(paused(&world).is_none());
}

#[tokio::test]
async fn an_unknown_service_is_not_found() {
    let result = world().rollbacks().rollback("nope", "c1").await;
    assert!(matches!(result, Err(Error::NotFound(_))));
}

#[tokio::test]
async fn a_failed_rollback_stays_paused_so_nothing_undoes_it() {
    let world = world();
    world.with(|s| s.failing.push("up web".into()));
    assert!(world.rollbacks().rollback("web", "c1").await.is_err());
    assert!(paused(&world).is_some());
}

#[tokio::test]
async fn a_paused_service_is_not_redeployed_by_a_sync() {
    let world = world();
    world.with(|s| {
        s.pauses.insert("web".into(), pause("c1"));
        s.changed_files = vec!["web/nginx.conf".into()];
    });
    world.synchronizer().run().await.unwrap();
    assert!(!world.happened("up web"));
}

#[tokio::test]
async fn a_retry_of_a_paused_service_is_dropped_not_run() {
    let world = world();
    world.with(|s| {
        s.pauses.insert("web".into(), pause("c1"));
        s.retries.push(PendingRetry {
            service: "web".into(),
            failures: 1,
            due: "2026-03-10T09:00:00Z".parse().unwrap(),
            recreate: false,
        });
    });
    world.synchronizer().retry_due().await.unwrap();
    assert!(!world.happened("up web"));
    assert!(world.with(|s| s.retries.is_empty()));
}

#[tokio::test]
async fn self_heal_leaves_a_paused_service_alone() {
    let world = world();
    world.with(|s| {
        s.options.entry("web".into()).or_default().self_heal = true;
        s.hashes.insert("app".into(), "new".into());
        s.pauses.insert("web".into(), pause("c1"));
    });
    assert!(world.healer().heal().await.unwrap().is_empty());
}

#[tokio::test]
async fn the_status_tells_which_commit_a_service_is_paused_at() {
    let world = world();
    world.with(|s| s.pauses.insert("web".into(), pause("c1")));
    let statuses = world.statuses().all().await.unwrap();
    assert_eq!(statuses[0].paused.as_deref(), Some("c1"));
}

#[tokio::test]
async fn resuming_deploys_what_git_has_now_and_ends_the_pause() {
    let world = world();
    world.with(|s| s.pauses.insert("web".into(), pause("c1")));
    world.rollbacks().resume("web").await.unwrap();
    assert!(paused(&world).is_none());
    assert!(world.happened("up web"));
    assert_eq!(
        world.with(|s| s.up_from.clone()),
        ["/data/web/docker-compose.yml"]
    );
}

fn pause(commit: &str) -> Pause {
    Pause {
        service: "web".into(),
        commit: commit.into(),
        since: "2026-03-10T09:00:00Z".parse().unwrap(),
    }
}

#[tokio::test]
async fn a_sync_deploy_that_queued_before_the_pause_does_not_run_after_it() {
    let world = world();
    world.with(|s| {
        s.pauses.insert(
            "web".into(),
            Pause {
                service: "web".into(),
                commit: "c1".into(),
                since: "2026-03-10T09:00:00Z".parse().unwrap(),
            },
        )
    });
    let deployer = world.deployer();
    for trigger in [Trigger::Sync, Trigger::Retry, Trigger::Heal] {
        assert!(deployer.deploy_as("web", trigger).await.is_err());
    }
    assert!(!world.happened("up web"));
    // Someone asking for it by hand still can.
    deployer.deploy_as("web", Trigger::Manual).await.unwrap();
}

#[tokio::test]
async fn refuses_when_the_service_needs_files_git_does_not_have() {
    let world = world();
    world.with(|s| s.missing_local = vec!["./data".into(), ".env".into()]);
    let result = world.rollbacks().rollback("web", "c1").await;
    let Err(Error::Invalid(message)) = result else {
        panic!("{result:?}")
    };
    assert!(message.contains("./data, .env"), "{message}");
    assert!(paused(&world).is_none(), "nothing was changed");
    assert!(!world.happened("up web"));
}
