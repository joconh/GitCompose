mod support;

use git_compose_application::error::Error;
use git_compose_application::ports::DirectoryEntry;
use git_compose_domain::service::ServiceState;
use support::*;

#[tokio::test]
async fn redeploys_only_the_services_touched_by_an_update() {
    let world = World::default();
    world.add_service("web", "a");
    world.add_service("other", "b");
    world.with(|s| s.changed_files = vec!["web/nginx.conf".into()]);
    let sync = world.synchronizer();
    sync.run().await.unwrap();
    assert!(world.position("git update") < world.position("up web"));
    assert!(!world.happened("up other"));
    assert!(world.happened("notify ok: Changes detected in git.\nSynced successfully."));
    let status = sync.status().await;
    assert!(status.is_running);
    assert_eq!(status.commit.unwrap().hash, "abc123");
    assert!(status.last_sync.is_some());
}

#[tokio::test]
async fn one_failing_service_does_not_stop_the_others() {
    let world = World::default();
    world.add_service("a", "x");
    world.add_service("b", "x");
    world.with(|s| {
        s.changed_files = vec!["a/f".into(), "b/f".into()];
        s.failing.push("up a".into());
    });
    world.synchronizer().run().await.unwrap();
    assert!(world.happened("up b"));
}

#[tokio::test]
async fn nothing_changed_means_no_notification() {
    let world = World::default();
    world.add_service("web", "a");
    world.synchronizer().run().await.unwrap();
    assert!(!world.happened("notify"));
    assert!(!world.happened("up "));
}

#[tokio::test]
async fn a_first_clone_does_not_deploy_everything() {
    let world = World::default();
    world.add_service("web", "a");
    world.with(|s| s.cloned = true);
    world.synchronizer().run().await.unwrap();
    assert!(!world.happened("git update"));
    assert!(!world.happened("up "));
}

#[tokio::test]
async fn a_failed_sync_is_visible_in_the_status() {
    let world = World::default();
    world.with(|s| s.failing.push("git update".into()));
    let sync = world.synchronizer();
    assert!(sync.run().await.is_err());
    assert!(!sync.status().await.is_running);
}

#[tokio::test]
async fn lists_services_with_their_aggregated_state() {
    let world = World::default();
    world.add_service("Web", "a");
    world.add_service("broken", "a");
    world.with(|s| {
        s.containers = vec![
            container("1", "web", "running"),
            container("2", "web", "exited"),
        ];
        s.failing.push("query project broken".into());
    });
    let services = world.inspector().services().await.unwrap();
    assert_eq!(services[0].state, ServiceState::Partial);
    assert_eq!(services[1].state, ServiceState::Unknown);
}

#[tokio::test]
async fn describes_containers() {
    let world = World::default();
    world.add_service("web", "a");
    let mut c = container("web-1", "web", "running");
    c.ports = vec!["80/tcp".into(), "443/tcp".into()];
    c.snapshot.health = Some("healthy".into());
    c.snapshot.started_at = Some("2026-03-10T09:08:00Z".into());
    c.labels
        .insert("gitcompose.migration.enabled".into(), "true".into());
    world.with(|s| s.containers = vec![c]);
    let view = world.inspector().containers("web").await.unwrap().remove(0);
    assert_eq!(view.id, "web-10123456");
    assert_eq!(
        (view.status.as_str(), view.state.as_str()),
        ("healthy", "running")
    );
    assert_eq!(view.uptime, "7s");
    assert_eq!(view.ports, "80/tcp, 443/tcp");
    assert!(view.migration_enabled);
}

#[tokio::test]
async fn audits_secrets_without_revealing_them() {
    let world = World::default();
    world.add_service("web", "<bw:db:password> <bw:db:token>");
    world.with(|s| s.vault.insert("db".into(), secret("s3cret")));
    let audit = world.inspector().audit_secrets("web").await.unwrap();
    assert_eq!(audit.len(), 2);
    assert!(audit[0].found);
    assert!(!audit[1].found);
    assert!(!format!("{audit:?}").contains("s3cret"));
}

#[tokio::test]
async fn audits_encrypted_files_and_flags_variables_the_compose_file_ignores() {
    let world = World::default();
    world.add_service("web", "image: app:${TAG}\nenvironment:\n  K: $API_KEY");
    world.with(|s| {
        s.encrypted.insert(
            "web".into(),
            vec![
                ("API_KEY".into(), "s3cret".into()),
                ("TAG".into(), "v1".into()),
                ("LEFTOVER".into(), "x".into()),
            ],
        )
    });
    let files = world.inspector().audit_secret_files("web").await.unwrap();
    assert_eq!(files.len(), 1);
    let used: Vec<_> = files[0]
        .variables
        .iter()
        .map(|v| (v.name.as_str(), v.used))
        .collect();
    assert_eq!(
        used,
        [("API_KEY", true), ("TAG", true), ("LEFTOVER", false)]
    );
    assert!(!format!("{files:?}").contains("s3cret"));

    world.add_service("plain", "image: nginx");
    assert!(
        world
            .inspector()
            .audit_secret_files("plain")
            .await
            .unwrap()
            .is_empty()
    );
    assert!(matches!(
        world.inspector().audit_secret_files("x").await,
        Err(Error::NotFound(_))
    ));
}

#[tokio::test]
async fn inspecting_an_unknown_service_is_not_found() {
    let inspector = World::default().inspector();
    assert!(matches!(
        inspector.files("x").await,
        Err(Error::NotFound(_))
    ));
    assert!(matches!(
        inspector.containers("x").await,
        Err(Error::NotFound(_))
    ));
}

fn with_backups() -> World {
    let world = World::default();
    add_database(&world);
    world.with(|s| {
        s.directories = [
            "data",
            "data_bkp_20260101000000",
            "data_bkp_20260201000000",
            "other_bkp_20260101000000",
        ]
        .into_iter()
        .map(|name| DirectoryEntry {
            name: name.into(),
            size: "1M".into(),
        })
        .collect();
    });
    world
}

#[tokio::test]
async fn lists_this_services_backups_newest_first() {
    let backups = with_backups().backups().list("db").await.unwrap();
    let names: Vec<_> = backups.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(
        names,
        ["data_bkp_20260201000000", "data_bkp_20260101000000"]
    );
    assert_eq!(backups[0].date, "2026-02-01 00:00:00");
}

#[tokio::test]
async fn deletes_only_well_formed_backups_of_the_service() {
    let world = with_backups();
    let backups = world.backups();
    for bad in [
        "data",
        "../data_bkp_20260101000000",
        "other_bkp_20260101000000",
    ] {
        assert!(
            matches!(backups.delete("db", bad).await, Err(Error::Invalid(_))),
            "{bad}"
        );
    }
    assert!(!world.happened("rm "));
    backups
        .delete("db", "data_bkp_20260101000000")
        .await
        .unwrap();
    assert!(world.happened("rm /srv/db/data_bkp_20260101000000"));
}

#[tokio::test]
async fn deploys_started_by_a_sync_are_recorded_as_such() {
    let world = World::default();
    world.add_service("web", "a");
    world.with(|s| s.changed_files = vec!["web/f".into()]);
    world.synchronizer().run().await.unwrap();
    let records = world.with(|s| s.records.clone());
    assert_eq!(records.len(), 1);
    assert_eq!(
        records[0].trigger,
        git_compose_domain::deploy::Trigger::Sync
    );
}

fn recreated(world: &World) -> Vec<bool> {
    world.with(|s| s.recreated.clone())
}

#[tokio::test]
async fn a_changed_mounted_file_recreates_the_service() {
    let world = World::default();
    world.add_service("web", "a");
    world.with(|s| s.changed_files = vec!["web/nginx.conf".into()]);
    world.synchronizer().run().await.unwrap();
    assert_eq!(recreated(&world), [true]);
}

#[tokio::test]
async fn a_changed_compose_file_alone_does_not() {
    let world = World::default();
    world.add_service("web", "a");
    world.with(|s| s.changed_files = vec!["web/docker-compose.yml".into()]);
    world.synchronizer().run().await.unwrap();
    assert_eq!(recreated(&world), [false]);
}

#[tokio::test]
async fn only_the_service_whose_file_changed_is_recreated() {
    let world = World::default();
    world.add_service("web", "a");
    world.add_service("api", "b");
    world
        .with(|s| s.changed_files = vec!["web/nginx.conf".into(), "api/docker-compose.yml".into()]);
    world.synchronizer().run().await.unwrap();
    // Deployed in the order the catalog lists them: web, then api.
    assert_eq!(recreated(&world), [true, false]);
}

#[tokio::test]
async fn duplicate_service_names_are_reported() {
    let world = World::default();
    world.add_service("web", "a");
    world.with(|s| {
        s.services
            .push(git_compose_application::ports::ServiceDefinition {
                name: "web".into(),
                directory: "old/web".into(),
                compose_path: "/data/old/web/docker-compose.yml".into(),
            });
        s.changed_files = vec!["web/f".into()];
    });
    world.synchronizer().run().await.unwrap();
    assert!(world.happened("notify error: Several directories are named `web`: old/web, web."));
}

#[tokio::test]
async fn lists_a_services_deploys_newest_first() {
    let world = World::default();
    world.add_service("web", "services: {}");
    world.add_service("other", "services: {}");
    world.deployer().deploy("web").await.unwrap();
    world.deployer().deploy("other").await.unwrap();
    world.with(|s| s.failing.push("up web".into()));
    let _ = world.deployer().deploy("web").await;

    let deploys = world.deploy_log().recent("web").await.unwrap();
    assert_eq!(deploys.len(), 2);
    assert_eq!(
        deploys[0].outcome,
        git_compose_domain::deploy::Outcome::Failed
    );
    assert!(deploys.iter().all(|d| d.service == "web"));
    assert!(matches!(
        world.deploy_log().recent("nope").await,
        Err(Error::NotFound(_))
    ));
}

#[tokio::test]
async fn the_diff_compares_git_with_the_last_deployed_file() {
    let world = World::default();
    world.add_service("web", "image: nginx:1\nenv: <bw:db:password>\n");
    world.with(|s| s.vault.insert("db".into(), secret("hunter2")));
    let log = world.deploy_log();

    let never = log.diff("web").await.unwrap();
    assert_eq!(never.deployed_commit, None);
    assert!(!never.has_changes);

    world.deployer().deploy("web").await.unwrap();
    let same = log.diff("web").await.unwrap();
    assert_eq!(same.deployed_commit.as_deref(), Some("abc123"));
    assert!(!same.has_changes);

    world.with(|s| {
        s.compose.insert(
            "web".into(),
            "image: nginx:2\nenv: <bw:db:password>\n".into(),
        )
    });
    let changed = log.diff("web").await.unwrap();
    assert!(changed.has_changes);
    // The placeholder stays as written: no secret value is ever read here.
    assert!(
        changed
            .lines
            .iter()
            .any(|l| l.text == "env: <bw:db:password>")
    );
}

#[tokio::test]
async fn a_failed_deploy_does_not_replace_the_file_the_diff_is_against() {
    let world = World::default();
    world.add_service("web", "image: nginx:1\n");
    world.deployer().deploy("web").await.unwrap();
    world.with(|s| {
        s.compose.insert("web".into(), "image: nginx:2\n".into());
        s.failing.push("up web".into());
    });
    let _ = world.deployer().deploy("web").await;
    let diff = world.deploy_log().diff("web").await.unwrap();
    assert!(diff.has_changes, "the failed deploy never applied nginx:2");
    assert!(matches!(
        world.deploy_log().diff("nope").await,
        Err(Error::NotFound(_))
    ));
}

fn manual(world: &World, service: &str) {
    world.with(|s| {
        s.options.entry(service.into()).or_default().sync =
            git_compose_domain::policy::SyncPolicy::Manual;
    });
}

#[tokio::test]
async fn a_manual_service_is_not_redeployed_by_a_sync() {
    let world = World::default();
    world.add_service("web", "a");
    world.add_service("api", "b");
    manual(&world, "web");
    world.with(|s| s.changed_files = vec!["web/nginx.conf".into(), "api/f".into()]);
    world.synchronizer().run().await.unwrap();
    assert!(!world.happened("up web"));
    assert!(world.happened("up api"));
}

#[tokio::test]
async fn a_manual_service_can_still_be_deployed_on_request() {
    let world = World::default();
    world.add_service("web", "a");
    manual(&world, "web");
    world.deployer().deploy("web").await.unwrap();
    assert!(world.happened("up web"));
}

#[tokio::test]
async fn the_status_tells_each_services_policy() {
    let world = World::default();
    world.add_service("web", "a");
    world.add_service("api", "b");
    manual(&world, "web");
    let policies: Vec<_> = world
        .statuses()
        .all()
        .await
        .unwrap()
        .into_iter()
        .map(|s| (s.name, s.policy.as_str()))
        .collect();
    assert_eq!(
        policies,
        [("web".into(), "manual"), ("api".into(), "automatic")]
    );
}

#[tokio::test]
async fn deploys_a_service_after_the_ones_it_names() {
    let world = World::default();
    // Listed alphabetically: api first, but it comes after db.
    world.add_service("api", "a");
    world.add_service("db", "b");
    world.with(|s| {
        s.options.entry("api".into()).or_default().after = vec!["db".into()];
        s.changed_files = vec!["api/f".into(), "db/f".into()];
    });
    world.synchronizer().run().await.unwrap();
    assert!(world.position("up db") < world.position("up api"));
}

#[tokio::test]
async fn a_failing_dependency_does_not_stop_the_others() {
    let world = World::default();
    world.add_service("api", "a");
    world.add_service("db", "b");
    world.with(|s| {
        s.options.entry("api".into()).or_default().after = vec!["db".into()];
        s.changed_files = vec!["api/f".into(), "db/f".into()];
        s.failing.push("up db".into());
    });
    world.synchronizer().run().await.unwrap();
    assert!(world.happened("up api"));
}
