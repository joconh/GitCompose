mod support;

use git_compose_domain::deploy::{DeployRecord, Outcome, Trigger};
use git_compose_domain::service::SyncState;
use support::*;

fn running(service: &str, hash: &str) -> git_compose_application::ports::RuntimeContainer {
    let mut c = container(&format!("web-{service}"), "web", "running");
    c.labels
        .insert("com.docker.compose.service".into(), service.into());
    c.labels
        .insert("com.docker.compose.config-hash".into(), hash.into());
    c
}

fn deployed(world: &World, commit: &str, outcome: Outcome) {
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

/// One service whose containers match what Git asks for.
fn in_sync() -> World {
    let world = World::default();
    world.add_service("web", "services: {}");
    world.with(|s| {
        s.hashes.insert("app".into(), "h1".into());
        s.containers.push(running("app", "h1"));
    });
    deployed(&world, "abc123", Outcome::Succeeded);
    world
}

async fn state(world: &World) -> SyncState {
    world.statuses().all().await.unwrap()[0].state
}

#[tokio::test]
async fn a_service_that_matches_git_is_synced() {
    assert_eq!(state(&in_sync()).await, SyncState::Synced);
}

#[tokio::test]
async fn a_different_hash_is_out_of_sync() {
    let world = in_sync();
    world.with(|s| s.hashes.insert("app".into(), "h2".into()));
    assert_eq!(state(&world).await, SyncState::OutOfSync);
}

#[tokio::test]
async fn a_failed_last_deploy_or_a_pending_retry_is_failed() {
    let world = in_sync();
    deployed(&world, "abc123", Outcome::Failed);
    assert_eq!(state(&world).await, SyncState::Failed);

    let world = in_sync();
    world.with(|s| {
        s.retries
            .push(git_compose_application::ports::PendingRetry {
                service: "web".into(),
                failures: 1,
                due: "2026-03-10T10:00:00Z".parse().unwrap(),
                recreate: false,
            })
    });
    assert_eq!(state(&world).await, SyncState::Failed);
}

#[tokio::test]
async fn a_deploy_in_progress_is_progressing() {
    let world = in_sync();
    world.with(|s| s.up_takes = std::time::Duration::from_secs(3600));
    let deployer = world.deployer();
    let running = tokio::spawn({
        let deployer = deployer.clone();
        async move { deployer.deploy("web").await }
    });
    tokio::task::yield_now().await;
    while !deployer.is_deploying("web") {
        tokio::task::yield_now().await;
    }
    let statuses = world.statuses_for(deployer);
    assert_eq!(
        statuses.all().await.unwrap()[0].state,
        SyncState::Progressing
    );
    running.abort();
}

#[tokio::test]
async fn a_changed_mounted_file_since_the_last_good_deploy_is_out_of_sync() {
    let world = in_sync();
    world.with(|s| {
        s.head = "def456".into();
        s.changed_since = vec!["web/nginx.conf".into()];
    });
    assert_eq!(state(&world).await, SyncState::OutOfSync);
    assert!(world.happened("git diff abc123 def456"));
}

#[tokio::test]
async fn changes_in_other_services_do_not_count() {
    let world = in_sync();
    world.with(|s| {
        s.head = "def456".into();
        s.changed_since = vec!["other/x.conf".into(), "web/docker-compose.yml".into()];
    });
    assert_eq!(state(&world).await, SyncState::Synced);
}

#[tokio::test]
async fn a_service_that_cannot_be_checked_is_unknown_and_the_others_still_answer() {
    let world = in_sync();
    world.add_service("db", "services: {}");
    world.with(|s| s.failing.push("hashes web".into()));
    let all = world.statuses().all().await.unwrap();
    assert_eq!(all[0].state, SyncState::Unknown);
    assert_ne!(all[1].state, SyncState::Unknown);
}

#[tokio::test]
async fn the_hashes_are_asked_once_per_commit() {
    let world = in_sync();
    let statuses = world.statuses();
    statuses.all().await.unwrap();
    statuses.all().await.unwrap();
    assert_eq!(
        world.events().iter().filter(|e| *e == "hashes web").count(),
        1
    );

    world.with(|s| s.head = "def456".into());
    statuses.all().await.unwrap();
    assert_eq!(
        world.events().iter().filter(|e| *e == "hashes web").count(),
        2
    );
}

#[tokio::test]
async fn the_hashes_are_asked_again_after_a_deploy() {
    let world = in_sync();
    let statuses = world.statuses();
    statuses.all().await.unwrap();
    // A deploy finished after the hashes were read: a secret may have changed.
    world.with(|s| {
        let mut record = s.records[0].clone();
        record.finished_at = "2026-03-10T09:09:00Z".parse().unwrap();
        s.records.push(record);
    });
    statuses.all().await.unwrap();
    assert_eq!(
        world.events().iter().filter(|e| *e == "hashes web").count(),
        2
    );
}

#[tokio::test]
async fn a_one_shot_container_that_finished_cleanly_is_synced() {
    let world = in_sync();
    world.with(|s| {
        s.containers[0].snapshot.state = "exited".into();
        s.containers[0].snapshot.exit_code = Some(0);
    });
    assert_eq!(state(&world).await, SyncState::Synced);
    world.with(|s| s.containers[0].snapshot.exit_code = Some(2));
    assert_eq!(state(&world).await, SyncState::OutOfSync);
}

#[tokio::test]
async fn before_the_first_clone_there_is_nothing_to_report_and_no_error() {
    let world = World::default();
    world.with(|s| s.head_fails = true);
    assert!(world.statuses().all().await.unwrap().is_empty());
}

#[tokio::test]
async fn without_a_readable_commit_every_service_is_unknown() {
    let world = in_sync();
    world.add_service("db", "services: {}");
    world.with(|s| s.head_fails = true);
    let all = world.statuses().all().await.unwrap();
    assert_eq!(all.len(), 2);
    assert!(all.iter().all(|s| s.state == SyncState::Unknown));
}

fn kept_compose(world: &World, content: &str) {
    world.deployed_service("web", content);
}

#[tokio::test]
async fn a_changed_hash_with_nothing_changed_in_git_is_flagged_as_a_secret() {
    let world = in_sync();
    world.with(|s| s.containers = vec![running("app", "old")]);
    // The file in Git is the one that was deployed.
    kept_compose(&world, "services: {}");
    let status = world.statuses().all().await.unwrap().remove(0);
    assert_eq!(status.state, SyncState::OutOfSync);
    assert!(status.secrets_changed);
}

#[tokio::test]
async fn a_changed_compose_file_explains_the_hash_so_it_is_not_flagged() {
    let world = in_sync();
    world.with(|s| s.containers = vec![running("app", "old")]);
    kept_compose(&world, "services: {app: {image: old}}");
    let status = world.statuses().all().await.unwrap().remove(0);
    assert_eq!(status.state, SyncState::OutOfSync);
    assert!(!status.secrets_changed);
}

#[tokio::test]
async fn a_service_that_matches_git_is_not_flagged() {
    let world = in_sync();
    kept_compose(&world, "services: {}");
    assert!(!world.statuses().all().await.unwrap()[0].secrets_changed);
}

fn sharing_network(world: &World) {
    world.with(|s| {
        s.options.insert(
            "web".into(),
            git_compose_domain::policy::ServiceOptions {
                shares_network: vec!["app".into()],
                ..Default::default()
            },
        )
    });
}

#[tokio::test]
async fn a_service_on_the_network_of_another_is_not_judged_by_its_hash() {
    // Compose puts the id of the other container in the hash it stores, which
    // `config --hash` cannot know, so the two never match.
    let world = in_sync();
    sharing_network(&world);
    world.with(|s| s.containers = vec![running("app", "with-container-id")]);
    kept_compose(&world, "services: {}");
    let status = world.statuses().all().await.unwrap().remove(0);
    assert_eq!(status.state, SyncState::Synced);
    assert!(!status.secrets_changed);
}

#[tokio::test]
async fn a_service_on_the_network_of_another_is_still_out_of_sync_when_it_stopped() {
    let world = in_sync();
    sharing_network(&world);
    world.with(|s| s.containers = vec![container("web-app", "web", "exited")]);
    world.with(|s| {
        s.containers[0]
            .labels
            .insert("com.docker.compose.service".into(), "app".into())
    });
    assert_eq!(state(&world).await, SyncState::OutOfSync);
}
