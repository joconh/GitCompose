mod support;

use std::sync::Arc;
use std::time::Duration;

use git_compose_application::error::Error;
use support::*;

/// Lets spawned work run until `reached` holds.
async fn until(world: &World, reached: impl Fn(&World) -> bool) {
    for _ in 0..1000 {
        if reached(world) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("never reached: {:#?}", world.events());
}

#[tokio::test(start_paused = true)]
async fn shutting_down_waits_for_a_migration_to_finish() {
    let world = World::default();
    add_database(&world);
    world.with(|s| s.ready_after = 20);
    let deployer = world.deployer();
    let running = tokio::spawn({
        let deployer = deployer.clone();
        async move { deployer.deploy("db").await }
    });
    until(&world, |w| w.happened("run pg_green_migration")).await;
    assert!(!world.happened("pipe"));

    deployer.shutdown().await;

    assert!(world.happened("Start api"), "dependents are back");
    assert!(world.happened("up db"), "the deploy completed");
    running.await.unwrap().unwrap();
}

#[tokio::test]
async fn no_deploy_starts_after_shutdown() {
    let world = World::default();
    add_database(&world);
    let deployer = world.deployer();
    deployer.shutdown().await;

    let error = deployer.deploy("db").await.unwrap_err();

    assert!(matches!(error, Error::Unavailable(_)), "{error:?}");
    assert!(!world.happened("Stop "));
    assert!(!world.happened("up "));
    // Someone has to know it still needs deploying.
    assert!(world.happened("notify error: Deployment skipped for `db`"));
}

#[tokio::test(start_paused = true)]
async fn a_queued_deploy_is_dropped_rather_than_started() {
    let world = World::default();
    world.add_service("web", "x");
    world.with(|s| s.up_takes = Duration::from_secs(5));
    let deployer = world.deployer();
    let spawn = || {
        let deployer = Arc::clone(&deployer);
        tokio::spawn(async move { deployer.deploy("web").await })
    };
    let first = spawn();
    until(&world, |w| w.with(|s| s.uploaded.len() == 1)).await;
    let queued = spawn();
    tokio::time::sleep(Duration::from_millis(10)).await;

    deployer.shutdown().await;

    first.await.unwrap().unwrap();
    assert!(matches!(queued.await.unwrap(), Err(Error::Unavailable(_))));
    assert_eq!(world.with(|s| s.uploaded.len()), 1);
}

#[tokio::test]
async fn a_deploy_refused_during_shutdown_is_recorded_as_skipped() {
    let world = World::default();
    world.add_service("web", "image: nginx");
    let deployer = world.deployer();
    deployer.shutdown().await;
    deployer.deploy("web").await.unwrap_err();
    let records = world.with(|s| s.records.clone());
    assert_eq!(records.len(), 1);
    assert_eq!(
        records[0].outcome,
        git_compose_domain::deploy::Outcome::Skipped
    );
}

#[tokio::test]
async fn a_deploy_the_sync_could_not_start_is_owed_to_the_next_start() {
    let world = World::default();
    world.add_service("web", "x");
    world.with(|s| s.changed_files = vec!["web/nginx.conf".into()]);
    let deployer = world.deployer();
    deployer.shutdown().await;

    world.synchronizer_for(deployer).run().await.unwrap();

    let owed = world.with(|s| s.retries.clone());
    assert_eq!(owed.len(), 1, "{owed:?}");
    assert_eq!(owed[0].service, "web");
    assert!(owed[0].due <= world.with(|s| s.clock).unwrap_or(owed[0].due));
    assert!(owed[0].recreate, "a mounted file changed");
    // The next start redeploys it, with the containers recreated.
    world.synchronizer().retry_due().await.unwrap();
    assert!(world.happened("up web"));
    assert!(world.with(|s| s.retries.is_empty()));
}

#[tokio::test]
async fn a_deploy_that_succeeds_leaves_nothing_owed_and_is_not_shown_as_failed() {
    let world = World::default();
    world.add_service("web", "x");
    world.with(|s| s.changed_files = vec!["web/f".into()]);
    world.synchronizer().run().await.unwrap();
    assert!(world.with(|s| s.retries.is_empty()));

    // An owed deploy is not a failure.
    world.with(|s| {
        s.retries
            .push(git_compose_application::ports::PendingRetry {
                service: "web".into(),
                failures: 0,
                due: "2026-03-10T09:08:07Z".parse().unwrap(),
                recreate: false,
            })
    });
    let states = world.statuses().all().await.unwrap();
    assert_ne!(
        states[0].state,
        git_compose_domain::service::SyncState::Failed
    );
}

#[tokio::test(start_paused = true)]
async fn maintenance_waits_for_a_deploy_and_holds_back_the_next_one() {
    let world = World::default();
    world.add_service("web", "x");
    world.with(|s| s.up_takes = Duration::from_secs(5));
    let deployer = world.deployer();
    let first = tokio::spawn({
        let deployer = Arc::clone(&deployer);
        async move { deployer.deploy("web").await }
    });
    until(&world, |w| w.with(|s| s.uploaded.len() == 1)).await;

    let order = Arc::new(std::sync::Mutex::new(Vec::new()));
    let maintenance = tokio::spawn({
        let (deployer, order) = (Arc::clone(&deployer), Arc::clone(&order));
        async move {
            deployer
                .exclusive(async { order.lock().unwrap().push("prune") })
                .await
        }
    });
    tokio::time::sleep(Duration::from_millis(10)).await;
    let second = tokio::spawn({
        let (deployer, order) = (Arc::clone(&deployer), Arc::clone(&order));
        async move {
            let result = deployer.deploy("web").await;
            order.lock().unwrap().push("second deploy");
            result
        }
    });

    first.await.unwrap().unwrap();
    maintenance.await.unwrap();
    second.await.unwrap().unwrap();
    assert_eq!(*order.lock().unwrap(), ["prune", "second deploy"]);
}
