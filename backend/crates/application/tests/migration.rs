mod support;

use git_compose_application::ports::{ExecOutput, Mount};
use support::*;

fn database() -> World {
    let world = World::default();
    add_database(&world);
    world
}

const BACKUP: &str = "mv data data_bkp_20260310090807";
const PROMOTE: &str = "mv data_migration_temp data";

#[tokio::test(start_paused = true)]
async fn migrates_then_deploys_in_a_safe_order() {
    let world = database();
    world.with(|s| s.ready_after = 3);
    world.deployer().deploy("db").await.unwrap();

    let order = [
        "Stop api",
        "rm /srv/db/data_migration_temp",
        "mkdir /srv/db/data_migration_temp",
        "run pg_green_migration",
        "exec pg_green_migration pg_isready",
        "pipe pg pg_green_migration",
        "discard pg_green_migration",
        "Stop pg",
        BACKUP,
        PROMOTE,
        "Start api",
        "up db",
    ];
    // `discard` also clears leftovers before `run`; look at events after the pipe.
    let events = world.events();
    let mut from = 0;
    for step in order {
        let at = events[from..]
            .iter()
            .position(|e| e.starts_with(step))
            .unwrap_or_else(|| panic!("{step:?} missing or out of order: {events:#?}"));
        from += at + 1;
    }
}

#[tokio::test(start_paused = true)]
async fn the_replacement_mirrors_the_original() {
    let world = database();
    world.deployer().deploy("db").await.unwrap();
    let spec = world.with(|s| s.specs[0].clone());
    assert_eq!(spec.image, "postgres:17");
    assert_eq!(spec.network.as_deref(), Some("db_default"));
    assert_eq!(spec.mounts[0].source, "/srv/db/data_migration_temp");
    assert_eq!(spec.mounts[0].destination, "/var/lib/postgresql/data");
    for pair in [
        ("POSTGRES_USER", "app"),
        ("POSTGRES_PASSWORD", "a=b"),
        ("PGDATA", "/var/lib/postgresql/data"),
    ] {
        assert!(
            spec.env.contains(&(pair.0.into(), pair.1.into())),
            "{pair:?}"
        );
    }
    let (dump, restore) = world.with(|s| s.pipes[0].clone());
    assert_eq!(dump.argv, ["pg_dumpall", "-U", "postgres"]);
    assert_eq!(restore.argv, ["psql", "-X", "-U", "app", "-d", "postgres"]);
    assert!(restore.env.contains(&("PGPASSWORD".into(), "a=b".into())));
}

/// Whatever fails before the swap, the original data stays where it is and
/// the dependents come back.
#[tokio::test(start_paused = true)]
async fn failures_before_the_swap_leave_the_original_untouched() {
    for failing in ["mkdir", "run pg_green", "exec pg_green", "pipe", "Stop pg"] {
        let world = database();
        world.with(|s| s.failing.push(failing.into()));
        assert!(world.deployer().deploy("db").await.is_err(), "{failing}");
        assert!(!world.happened("mv "), "{failing}");
        assert!(!world.happened("up "), "{failing}");
        assert!(world.happened("Start api"), "{failing}");
        assert!(
            world.happened("notify error: ❌ Migration failed"),
            "{failing}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn sql_errors_during_restore_abort_the_migration() {
    let world = database();
    world.with(|s| {
        s.restore_output = ExecOutput {
            exit_code: 0,
            stderr: "ERROR:  relation \"users\" does not exist".into(),
        }
    });
    assert!(world.deployer().deploy("db").await.is_err());
    assert!(!world.happened("mv "));
    assert!(world.happened("rm /srv/db/data_migration_temp"));
}

#[tokio::test(start_paused = true)]
async fn the_expected_duplicate_role_is_not_an_error() {
    let world = database();
    world.with(|s| s.restore_output.stderr = "ERROR:  role \"app\" already exists".into());
    world.deployer().deploy("db").await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn gives_up_when_the_replacement_never_becomes_ready() {
    let world = database();
    world.with(|s| s.ready_after = 1000);
    assert!(world.deployer().deploy("db").await.is_err());
    assert!(!world.happened("pipe"));
}

#[tokio::test(start_paused = true)]
async fn rolls_back_a_half_done_swap() {
    let world = database();
    world.with(|s| s.failing.push(PROMOTE.into()));
    assert!(world.deployer().deploy("db").await.is_err());
    assert!(world.happened("mv data_bkp_20260310090807 data"));
    assert!(world.happened("Start pg"));
    assert!(world.happened("Start api"));
}

#[tokio::test]
async fn a_minor_upgrade_deploys_directly() {
    let world = database();
    world.with(|s| s.images.insert("postgres".into(), "postgres:16.4".into()));
    world.deployer().deploy("db").await.unwrap();
    assert!(!world.happened("run "));
}

#[tokio::test]
async fn an_unsupported_driver_blocks_the_deploy() {
    let world = database();
    world.with(|s| {
        s.containers[0]
            .labels
            .insert("gitcompose.migration.driver".into(), "mysql".into());
    });
    assert!(world.deployer().deploy("db").await.is_err());
    assert!(!world.happened("up "));
    assert!(!world.happened("Stop "));
}

#[tokio::test]
async fn missing_secrets_are_detected_before_anything_is_migrated() {
    let world = database();
    world.with(|s| s.compose.insert("db".into(), "<bw:gone:password>".into()));
    assert!(world.deployer().deploy("db").await.is_err());
    assert!(!world.happened("Stop "));
}

#[tokio::test]
async fn an_unreachable_runtime_blocks_the_deploy() {
    let world = database();
    world.with(|s| s.failing.push("query project db".into()));
    assert!(world.deployer().deploy("db").await.is_err());
    assert!(!world.happened("up "));
}

fn with_pgdata(path: &str) -> World {
    let world = database();
    world.with(|s| s.containers[0].env.insert("PGDATA".into(), path.into()));
    world
}

/// The deploy is refused before anything is stopped, created or moved.
async fn assert_refused(world: &World) {
    let error = world.deployer().deploy("db").await.unwrap_err();
    assert!(error.to_string().contains("PGDATA"), "{error}");
    for step in ["Stop ", "run ", "mkdir ", "mv ", "up "] {
        assert!(!world.happened(step), "{step}: {:#?}", world.events());
    }
    assert!(world.happened("notify error: Deployment failed for `db`"));
}

#[tokio::test]
async fn refuses_to_migrate_when_pgdata_is_outside_the_volume() {
    for path in [
        "/var/lib/postgresql/18/docker",
        "/var/lib/postgresql/data-new",
        "relative",
    ] {
        assert_refused(&with_pgdata(path)).await;
    }
}

#[tokio::test]
async fn refuses_to_migrate_when_another_mount_covers_pgdata() {
    let world = with_pgdata("/var/lib/postgresql/data/pgdata");
    world.with(|s| {
        s.containers[0].mounts.push(Mount {
            source: "/srv/elsewhere".into(),
            destination: "/var/lib/postgresql/data/pgdata".into(),
        })
    });
    assert_refused(&world).await;
}

#[tokio::test(start_paused = true)]
async fn migrates_when_pgdata_is_a_subdirectory_of_the_volume() {
    let world = with_pgdata("/var/lib/postgresql/data/pgdata");
    world.deployer().deploy("db").await.unwrap();
    assert!(world.happened(PROMOTE));
}

#[tokio::test]
async fn an_unusual_pgdata_does_not_block_ordinary_deploys() {
    let world = with_pgdata("/elsewhere");
    world.with(|s| s.images.insert("postgres".into(), "postgres:16.4".into()));
    world.deployer().deploy("db").await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_volume_the_image_declares_above_the_data_volume_is_harmless() {
    // PostgreSQL 18+ images declare /var/lib/postgresql, so Docker adds a mount there.
    let world = with_pgdata("/var/lib/postgresql/data/pgdata");
    world.with(|s| {
        s.containers[0].mounts.insert(
            0,
            Mount {
                source: "/var/lib/docker/volumes/anonymous/_data".into(),
                destination: "/var/lib/postgresql".into(),
            },
        )
    });
    world.deployer().deploy("db").await.unwrap();
    assert!(world.happened(PROMOTE));
}

fn host_has(world: &World, names: &[&str]) {
    world.with(|s| s.host_names = names.iter().map(|n| n.to_string()).collect());
}

#[tokio::test(start_paused = true)]
async fn an_interrupted_swap_is_completed_before_the_deploy() {
    let world = database();
    world.with(|s| s.images.insert("postgres".into(), "postgres:16".into()));
    host_has(&world, &["data_bkp_20260310090807", "data_migration_temp"]);
    world.deployer().deploy("db").await.unwrap();
    assert!(world.position("mv data_migration_temp data") < world.position("up db"));
    assert!(world.happened("notify ok: ⚠️ Recovery: completed"));
}

#[tokio::test(start_paused = true)]
async fn an_interrupted_swap_without_new_data_restores_the_backup() {
    let world = database();
    host_has(&world, &["data_bkp_20260310090807"]);
    world.with(|s| s.images.insert("postgres".into(), "postgres:16".into()));
    world.deployer().deploy("db").await.unwrap();
    assert!(world.position("mv data_bkp_20260310090807 data") < world.position("up db"));
}

#[tokio::test(start_paused = true)]
async fn an_unfinished_copy_is_discarded() {
    let world = database();
    host_has(&world, &["data", "data_migration_temp"]);
    world.with(|s| s.images.insert("postgres".into(), "postgres:16".into()));
    world.deployer().deploy("db").await.unwrap();
    assert!(world.happened("rm /srv/db/data_migration_temp"));
    assert!(world.happened("notify ok: ⚠️ Recovery: removed"));
}

#[tokio::test(start_paused = true)]
async fn a_failed_recovery_blocks_the_deploy() {
    let world = database();
    host_has(&world, &["data_migration_temp"]);
    world.with(|s| s.failing.push("mv data_migration_temp data".into()));
    assert!(world.deployer().deploy("db").await.is_err());
    assert!(!world.happened("up db"));
}

#[tokio::test(start_paused = true)]
async fn a_healthy_directory_needs_no_recovery() {
    let world = database();
    host_has(&world, &["data"]);
    world.with(|s| s.images.insert("postgres".into(), "postgres:16".into()));
    world.deployer().deploy("db").await.unwrap();
    assert!(!world.happened("notify ok: ⚠️ Recovery"));
}

#[tokio::test(start_paused = true)]
async fn too_little_disk_space_stops_the_migration_before_anything_is_touched() {
    let world = database();
    world.with(|s| {
        s.disk = Some(git_compose_application::ports::DiskSpace {
            used_kib: 10 * 1024,
            free_kib: 11 * 1024,
        })
    });
    assert!(world.deployer().deploy("db").await.is_err());
    assert!(!world.happened("Stop"));
    assert!(!world.happened("mkdir"));
    assert!(!world.happened("up db"));
    assert!(
        world.happened("notify error: ❌ Migration failed. Deploy aborted.\nNot enough disk space")
    );
}

#[tokio::test(start_paused = true)]
async fn stops_every_running_container_of_the_project_not_only_those_that_declare_it() {
    let world = database();
    // A worker that writes to the database without `depends_on`, one that is
    // already stopped, and a container of another project.
    world.with(|s| {
        s.containers.push(container("worker", "db", "running"));
        s.containers.push(container("cron", "db", "exited"));
        s.containers
            .push(container("elsewhere", "other", "running"));
    });
    world.deployer().deploy("db").await.unwrap();

    assert!(world.happened("Stop worker"));
    assert!(world.happened("Start worker"));
    assert!(!world.happened("Stop cron"));
    assert!(!world.happened("Start cron"));
    assert!(!world.happened("Stop elsewhere"));
    let stop = world.position("Stop worker");
    assert!(stop < world.position("pipe pg"), "stopped before the dump");
    assert!(world.position("Start worker") > world.position(PROMOTE));
}

#[tokio::test(start_paused = true)]
async fn the_project_comes_back_when_the_migration_fails() {
    let world = database();
    world.with(|s| {
        s.containers.push(container("worker", "db", "running"));
        s.failing.push("pipe pg".into());
    });
    assert!(world.deployer().deploy("db").await.is_err());
    assert!(world.happened("Start worker"));
    assert!(world.happened("Start api"));
}
