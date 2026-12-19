//! The real migration, from `compose up` to the data afterwards.
//! `cargo test -- --ignored`. Creates only `gc-test-*` resources.
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use git_compose_adapters::bitwarden::{BitwardenCli, BitwardenConfig};
use git_compose_adapters::catalog::FileCatalog;
use git_compose_adapters::clock::SystemClock;
use git_compose_adapters::compose::ComposeCli;
use git_compose_adapters::docker::DockerEngine;
use git_compose_adapters::git::{GitConfig, LibGit};
use git_compose_adapters::store::SqliteStore;
use git_compose_adapters::telegram::Telegram;
use git_compose_application::{Backups, DeployDeps, Deployer, MigrationDeps, Migrator};

const PROJECT: &str = "gc-test-db";
const DATABASE: &str = "gc-test-pg";
const DEPENDENT: &str = "gc-test-api";

fn docker(args: &[&str]) -> (bool, String) {
    let output = Command::new("docker").args(args).output().unwrap();
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    (output.status.success(), text)
}

fn compose_file(root: &Path, version: u32, dump_user: &str) {
    let data = root.join("data");
    let yaml = format!(
        r#"services:
  postgres:
    image: postgres:{version}-alpine
    container_name: {DATABASE}
    environment:
      POSTGRES_USER: app
      POSTGRES_PASSWORD: "a=b c"
      POSTGRES_DB: appdb
    labels:
      gitcompose.migration.enabled: "true"
      gitcompose.migration.driver: postgres
      gitcompose.migration.user: {dump_user}
    volumes:
      - {}:/var/lib/postgresql/data
"#,
        data.display()
    );
    fs::write(root.join(PROJECT).join("docker-compose.yml"), yaml).unwrap();
}

async fn wait_ready() {
    for _ in 0..90 {
        if docker(&[
            "exec",
            DATABASE,
            "pg_isready",
            "-h",
            "127.0.0.1",
            "-U",
            "app",
        ])
        .0
        {
            return;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    panic!("database never became ready");
}

fn sql(statement: &str) -> String {
    let (ok, out) = docker(&[
        "exec", DATABASE, "psql", "-U", "app", "-d", "appdb", "-tAc", statement,
    ]);
    assert!(ok, "{statement}");
    out
}

fn running(name: &str) -> bool {
    docker(&["inspect", name, "--format", "{{.State.Running}}"]).1 == "true"
}

fn server_major() -> String {
    sql("show server_version_num")[..2].to_string()
}

fn assert_data() {
    assert_eq!(sql("select count(*), sum(id) from items"), "5000|12502500");
    assert_eq!(
        sql("select rolname from pg_roles where rolname = 'reader'"),
        "reader"
    );
}

struct Cleanup(std::path::PathBuf);

impl Drop for Cleanup {
    fn drop(&mut self) {
        docker(&[
            "rm",
            "-fv",
            DATABASE,
            DEPENDENT,
            "gc-test-pg_green_migration",
        ]);
        docker(&["network", "rm", "gc-test-db_default"]);
        // Postgres files belong to another user; remove them from a container.
        let mount = format!("{}:/t", self.0.display());
        docker(&[
            "run",
            "--rm",
            "-v",
            &mount,
            "alpine:3.20",
            "sh",
            "-c",
            "rm -rf /t/data*",
        ]);
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs Docker"]
async fn migrates_a_real_postgres_up_and_down_without_losing_data() {
    let temp = tempfile::Builder::new()
        .prefix("gc-test-")
        .tempdir()
        .unwrap();
    let root = temp.path().canonicalize().unwrap();
    fs::create_dir_all(root.join(PROJECT)).unwrap();
    let _cleanup = Cleanup(root.clone());

    let engine = Arc::new(DockerEngine::connect().unwrap());
    let catalog = Arc::new(FileCatalog::new(&root));
    let secrets = Arc::new(BitwardenCli::new(BitwardenConfig::default()));
    let notifier = Arc::new(Telegram::new(None, None, String::new()));
    let migrator = Migrator::new(MigrationDeps {
        catalog: catalog.clone(),
        containers: engine.clone(),
        control: engine.clone(),
        workbench: engine.clone(),
        directories: engine.clone(),
        secrets: secrets.clone(),
        notifier: notifier.clone(),
        clock: Arc::new(SystemClock),
    });
    let store = Arc::new(SqliteStore::open(&root.join(".state/state.db"), 50).unwrap());
    let deployer = Deployer::new(DeployDeps {
        catalog: catalog.clone(),
        compose: Arc::new(ComposeCli::new("docker")),
        secrets,
        files: Arc::new(git_compose_adapters::sops::SopsFiles::new(
            root.clone(),
            "sops",
        )),
        notifier,
        migrator,
        git: Arc::new(LibGit::new(GitConfig {
            url: None,
            work_dir: root.clone(),
            ssh_key: None,
            known_hosts: None,
            ..GitConfig::default()
        })),
        history: store.clone(),
        deployed: store.clone(),
        retries: store.clone(),
        pauses: store,
        clock: Arc::new(SystemClock),
    });

    // Version 16 with some data and a client that depends on it.
    compose_file(&root, 16, "app");
    deployer.deploy(PROJECT).await.unwrap();
    wait_ready().await;
    sql("create table items as select generate_series(1, 5000) as id");
    sql("create role reader");
    let label = format!("gitcompose.depends_on={DATABASE}");
    docker(&["rm", "-f", DEPENDENT]);
    assert!(
        docker(&[
            "run",
            "-d",
            "--name",
            DEPENDENT,
            "-l",
            &label,
            "alpine:3.20",
            "sleep",
            "900"
        ])
        .0
    );

    // A dump that cannot run must leave everything as it was.
    compose_file(&root, 16, "nobody");
    deployer.deploy(PROJECT).await.unwrap();
    wait_ready().await;
    compose_file(&root, 17, "nobody");
    assert!(deployer.deploy(PROJECT).await.is_err());
    assert_eq!(server_major(), "16");
    assert_data();
    assert!(running(DEPENDENT));
    assert!(!root.join("data_migration_temp").exists());

    // Upgrade.
    compose_file(&root, 16, "app");
    deployer.deploy(PROJECT).await.unwrap();
    wait_ready().await;
    compose_file(&root, 17, "app");
    deployer.deploy(PROJECT).await.unwrap();
    wait_ready().await;
    assert_eq!(server_major(), "17");
    assert_data();
    assert!(running(DEPENDENT));

    let backups = Backups::new(catalog, engine.clone(), engine);
    let listed = backups.list(PROJECT).await.unwrap();
    assert_eq!(listed.len(), 1, "{listed:?}");

    // Downgrade.
    tokio::time::sleep(Duration::from_secs(1)).await;
    compose_file(&root, 16, "app");
    deployer.deploy(PROJECT).await.unwrap();
    wait_ready().await;
    assert_eq!(server_major(), "16");
    assert_data();

    for backup in backups.list(PROJECT).await.unwrap() {
        backups.delete(PROJECT, &backup.name).await.unwrap();
    }
    assert!(backups.list(PROJECT).await.unwrap().is_empty());
}
