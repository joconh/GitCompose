//! One in-memory implementation of every port, recording what was done.
#![allow(dead_code)]

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use futures::StreamExt;
use futures::stream::BoxStream;
use git_compose_application::error::{Error, Result};
use git_compose_application::ports::*;
use git_compose_application::{
    ActionRunner, Backups, ContainerOperator, DeployDeps, DeployLog, Deployer, Healer,
    ImageUpdates, Inspector, MigrationDeps, Migrator, Pruner, Rollbacks, SyncStatuses,
    Synchronizer,
};
use git_compose_domain::actions::{Action, ActionRun};
use git_compose_domain::container::ContainerSnapshot;
use git_compose_domain::deploy::DeployRecord;
use git_compose_domain::policy::ServiceOptions;
use git_compose_domain::secrets::VaultItem;
use git_compose_domain::system::{DiskUsage, PruneReport, ResourceUsage};

#[derive(Default)]
pub struct State {
    pub events: Vec<String>,
    /// Any operation whose event starts with one of these fails.
    pub failing: Vec<String>,
    /// What the encrypted files of a directory hold.
    pub encrypted: HashMap<String, Vec<(String, String)>>,
    pub cloned: bool,
    pub changed_files: Vec<String>,
    /// What `incoming` reports.
    pub incoming: Option<Incoming>,
    pub services: Vec<ServiceDefinition>,
    pub compose: HashMap<String, String>,
    pub options: HashMap<String, ServiceOptions>,
    pub pauses: HashMap<String, Pause>,
    /// What `images` gives for a service.
    pub service_images: HashMap<String, Vec<String>>,
    pub local_digests: HashMap<String, Vec<String>>,
    pub remote_digests: HashMap<String, String>,
    /// The time, when a test moves it.
    pub clock: Option<DateTime<Utc>>,
    /// The compose file each `up` ran from.
    pub up_from: Vec<String>,
    pub user_stops: std::collections::HashSet<String>,
    pub images: HashMap<String, String>,
    pub containers: Vec<RuntimeContainer>,
    pub vault: HashMap<String, VaultItem>,
    pub directories: Vec<DirectoryEntry>,
    /// Directories in the data directory's parent.
    pub host_names: Vec<String>,
    pub disk: Option<DiskSpace>,
    pub hashes: BTreeMap<String, String>,
    pub head: String,
    pub head_fails: bool,
    pub deployed: HashMap<String, DeployedCompose>,
    /// What `options_in` gives for a compose file, by its content.
    pub content_options: HashMap<String, ServiceOptions>,
    /// What `missing_local_files` reports.
    pub missing_local: Vec<String>,
    /// What `changed_between` returns.
    pub changed_since: Vec<String>,
    pub restore_output: ExecOutput,
    pub ready_after: u32,
    pub uploaded: Vec<Option<Injection>>,
    pub specs: Vec<ContainerSpec>,
    pub pipes: Vec<(Exec, Exec)>,
    /// Makes `compose up` take this long.
    pub up_takes: std::time::Duration,
    pub pruned_volumes: Option<bool>,
    /// Keeps log streams open after their lines.
    pub follow_logs: bool,
    pub records: Vec<DeployRecord>,
    /// What `compose up` prints.
    pub compose_output: String,
    pub retries: Vec<PendingRetry>,
    /// Whether each `compose up` was told to recreate.
    pub recreated: Vec<bool>,
    /// The actions of each service.
    pub actions: HashMap<String, Vec<Action>>,
    pub action_runs: Vec<ActionRun>,
    /// What a command prints, and whether it fails (the reason).
    pub command_output: String,
    pub command_failure: Option<String>,
}

#[derive(Default, Clone)]
pub struct World(pub Arc<Mutex<State>>);

impl World {
    pub fn with<T>(&self, change: impl FnOnce(&mut State) -> T) -> T {
        change(&mut self.0.lock().unwrap())
    }

    pub fn events(&self) -> Vec<String> {
        self.with(|s| s.events.clone())
    }

    /// Position of the first event starting with `prefix`.
    pub fn position(&self, prefix: &str) -> usize {
        let events = self.events();
        events
            .iter()
            .position(|e| e.starts_with(prefix))
            .unwrap_or_else(|| panic!("no event {prefix:?} in {events:#?}"))
    }

    pub fn happened(&self, prefix: &str) -> bool {
        self.events().iter().any(|e| e.starts_with(prefix))
    }

    fn record(&self, event: String) -> Result<()> {
        self.with(|s| {
            let fails = s.failing.iter().any(|f| event.starts_with(f.as_str()));
            s.events.push(event.clone());
            if fails {
                Err(Error::External(format!("{event} failed")))
            } else {
                Ok(())
            }
        })
    }

    pub fn add_service(&self, name: &str, compose: &str) {
        self.with(|s| {
            s.services.push(ServiceDefinition {
                name: name.into(),
                directory: name.into(),
                compose_path: format!("/data/{name}/docker-compose.yml"),
            });
            s.compose.insert(name.into(), compose.into());
        });
    }
}

pub fn container(name: &str, project: &str, state: &str) -> RuntimeContainer {
    RuntimeContainer {
        id: format!("{name}0123456789abcdef"),
        name: name.into(),
        image: "nginx:1".into(),
        labels: HashMap::from([("com.docker.compose.project".into(), project.into())]),
        snapshot: ContainerSnapshot {
            state: state.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

/// A Postgres container that opted into migration, plus a new major image.
pub fn add_database(world: &World) {
    let mut db = container("pg", "db", "running");
    db.image = "postgres:16".into();
    for (key, value) in [
        ("com.docker.compose.service", "postgres"),
        ("gitcompose.migration.enabled", "true"),
        ("gitcompose.migration.driver", "postgres"),
    ] {
        db.labels.insert(key.into(), value.into());
    }
    db.mounts = vec![Mount {
        source: "/srv/db/data".into(),
        destination: "/var/lib/postgresql/data".into(),
    }];
    db.env = HashMap::from([
        ("POSTGRES_USER".into(), "app".into()),
        ("POSTGRES_PASSWORD".into(), "a=b".into()),
    ]);
    db.networks = vec!["db_default".into()];
    let mut dependent = container("api", "api", "running");
    dependent
        .labels
        .insert("gitcompose.depends_on".into(), "pg".into());
    world.add_service("db", "services: {}");
    world.with(|s| {
        s.containers.extend([db, dependent]);
        s.images.insert("postgres".into(), "postgres:17".into());
    });
}

#[async_trait]
impl GitRepository for World {
    async fn ensure_cloned(&self) -> Result<bool> {
        self.record("git clone?".into())?;
        Ok(self.with(|s| s.cloned))
    }
    async fn update(&self) -> Result<Update> {
        self.record("git update".into())?;
        Ok(Update {
            changed_files: self.with(|s| s.changed_files.clone()),
        })
    }
    async fn head(&self) -> Result<Commit> {
        if self.with(|s| s.head_fails) {
            return Err(Error::External("no commit yet".into()));
        }
        Ok(Commit {
            hash: self.with(|s| {
                if s.head.is_empty() {
                    "abc123".into()
                } else {
                    s.head.clone()
                }
            }),
            message: "latest".into(),
        })
    }
    async fn incoming(&self) -> Result<Option<Incoming>> {
        self.record("git incoming".into())?;
        Ok(self.with(|s| s.incoming.clone()))
    }
    async fn export(&self, commit: &str, directory: &str, dest: &str) -> Result<()> {
        self.record(format!("export {commit} {directory} {dest}"))
    }
    async fn changed_between(&self, from: &str, to: &str) -> Result<Vec<String>> {
        self.record(format!("git diff {from} {to}"))?;
        Ok(self.with(|s| s.changed_since.clone()))
    }
}

#[async_trait]
impl ServiceCatalog for World {
    async fn read_actions(&self, service: &ServiceDefinition) -> Result<Vec<Action>> {
        Ok(self.with(|s| s.actions.get(&service.name).cloned().unwrap_or_default()))
    }
    async fn list(&self) -> Result<Vec<ServiceDefinition>> {
        Ok(self.with(|s| s.services.clone()))
    }
    async fn read_compose(&self, service: &ServiceDefinition) -> Result<String> {
        Ok(self.with(|s| s.compose[&service.name].clone()))
    }
    async fn image_of(&self, _: &ServiceDefinition, key: &str) -> Result<Option<String>> {
        Ok(self.with(|s| s.images.get(key).cloned()))
    }
    async fn images(&self, service: &ServiceDefinition) -> Result<Vec<String>> {
        Ok(self.with(|s| {
            s.service_images
                .get(&service.name)
                .cloned()
                .unwrap_or_default()
        }))
    }
    async fn missing_local_files(&self, _: &str) -> Result<Vec<String>> {
        Ok(self.with(|s| s.missing_local.clone()))
    }
    async fn options_in(&self, compose: &str) -> Result<ServiceOptions> {
        Ok(self.with(|s| s.content_options.get(compose).cloned().unwrap_or_default()))
    }
    async fn options(&self, service: &ServiceDefinition) -> Result<ServiceOptions> {
        Ok(self.with(|s| s.options.get(&service.name).cloned().unwrap_or_default()))
    }
    async fn read_files(&self, service: &ServiceDefinition) -> Result<BTreeMap<String, String>> {
        Ok(BTreeMap::from([(
            "docker-compose.yml".into(),
            self.read_compose(service).await?,
        )]))
    }
}

#[async_trait]
impl ContainerQuery for World {
    async fn in_project(&self, project: &str) -> Result<Vec<RuntimeContainer>> {
        self.record(format!("query project {project}"))?;
        Ok(self.with(|s| {
            s.containers
                .iter()
                .filter(|c| {
                    c.labels
                        .get("com.docker.compose.project")
                        .is_some_and(|p| p == project)
                })
                .cloned()
                .collect()
        }))
    }
    async fn running_with_label(&self, key: &str, value: &str) -> Result<Vec<RuntimeContainer>> {
        Ok(self.with(|s| {
            s.containers
                .iter()
                .filter(|c| c.snapshot.state == "running")
                .filter(|c| c.labels.get(key).is_some_and(|v| v == value))
                .cloned()
                .collect()
        }))
    }
}

#[async_trait]
impl ImageRegistry for World {
    async fn local_digests(&self, reference: &str) -> Result<Vec<String>> {
        Ok(self.with(|s| s.local_digests.get(reference).cloned().unwrap_or_default()))
    }
    async fn remote_digest(&self, reference: &str) -> Result<String> {
        self.record(format!("registry {reference}"))?;
        self.with(|s| s.remote_digests.get(reference).cloned())
            .ok_or_else(|| Error::NotFound(reference.into()))
    }
}

#[async_trait]
impl Pauses for World {
    async fn pause(&self, pause: &Pause) -> Result<()> {
        self.with(|s| s.pauses.insert(pause.service.clone(), pause.clone()));
        Ok(())
    }
    async fn resume(&self, service: &str) -> Result<()> {
        self.with(|s| s.pauses.remove(service));
        Ok(())
    }
    async fn get(&self, service: &str) -> Result<Option<Pause>> {
        Ok(self.with(|s| s.pauses.get(service).cloned()))
    }
}

#[async_trait]
impl UserStops for World {
    async fn mark(&self, id: &str) -> Result<()> {
        self.with(|s| s.user_stops.insert(id.to_string()));
        Ok(())
    }
    async fn clear(&self, id: &str) -> Result<()> {
        self.with(|s| s.user_stops.remove(id));
        Ok(())
    }
    async fn stopped(&self) -> Result<std::collections::HashSet<String>> {
        Ok(self.with(|s| s.user_stops.clone()))
    }
}

#[async_trait]
impl ContainerControl for World {
    async fn perform(&self, id: &str, action: ContainerAction) -> Result<()> {
        let name = id.trim_end_matches("0123456789abcdef");
        self.record(format!("{action:?} {name}"))
    }
}

#[async_trait]
impl ContainerWorkbench for World {
    async fn run(&self, spec: &ContainerSpec) -> Result<()> {
        self.with(|s| s.specs.push(spec.clone()));
        self.record(format!("run {}", spec.name))
    }
    async fn discard(&self, name: &str) -> Result<()> {
        self.record(format!("discard {name}"))
    }
    async fn exec(&self, command: &Exec) -> Result<ExecOutput> {
        self.record(format!("exec {} {}", command.container, command.argv[0]))?;
        let exit_code = self.with(|s| {
            if s.ready_after == 0 {
                0
            } else {
                s.ready_after = s.ready_after.saturating_sub(1);
                1
            }
        });
        Ok(ExecOutput {
            exit_code,
            stderr: String::new(),
        })
    }
    async fn pipe(&self, from: &Exec, to: &Exec) -> Result<ExecOutput> {
        self.with(|s| s.pipes.push((from.clone(), to.clone())));
        self.record(format!("pipe {} {}", from.container, to.container))?;
        Ok(self.with(|s| s.restore_output.clone()))
    }
}

#[async_trait]
impl HostDirectories for World {
    async fn names(&self, _: &str) -> Result<Vec<String>> {
        Ok(self.with(|s| s.host_names.clone()))
    }
    async fn usage(&self, _: &str, _: &str) -> Result<DiskSpace> {
        Ok(self.with(|s| {
            s.disk.unwrap_or(DiskSpace {
                used_kib: 1,
                free_kib: u64::MAX,
            })
        }))
    }
    async fn list(&self, _: &str) -> Result<Vec<DirectoryEntry>> {
        Ok(self.with(|s| s.directories.clone()))
    }
    async fn create_empty(&self, parent: &str, name: &str) -> Result<()> {
        self.record(format!("mkdir {parent}/{name}"))
    }
    async fn rename(&self, _: &str, from: &str, to: &str) -> Result<()> {
        self.record(format!("mv {from} {to}"))
    }
    async fn remove(&self, parent: &str, name: &str) -> Result<()> {
        self.record(format!("rm {parent}/{name}"))
    }
}

#[async_trait]
impl ContainerStreams for World {
    async fn logs(&self, id: &str) -> Result<BoxStream<'static, Result<String>>> {
        self.record(format!("logs {id}"))?;
        let lines = futures::stream::iter([Ok("line 1\n".to_string()), Ok("line 2\n".to_string())]);
        if self.with(|s| s.follow_logs) {
            return Ok(lines.chain(futures::stream::pending()).boxed());
        }
        Ok(lines.boxed())
    }
    async fn stats(&self, id: &str) -> Result<BoxStream<'static, Result<StatsSample>>> {
        self.record(format!("stats {id}"))?;
        let sample = StatsSample {
            cpu_percent: 1.5,
            memory: 2,
            memory_limit: 3,
        };
        Ok(futures::stream::iter([Ok(sample)]).boxed())
    }
}

#[async_trait]
impl SystemMaintenance for World {
    async fn disk_usage(&self) -> Result<DiskUsage> {
        self.record("disk usage".into())?;
        Ok(DiskUsage {
            images: ResourceUsage {
                count: 2,
                bytes: 100,
            },
            ..Default::default()
        })
    }
    async fn prune(&self, include_volumes: bool) -> Result<PruneReport> {
        self.with(|s| s.pruned_volumes = Some(include_volumes));
        self.record("prune".into())?;
        Ok(PruneReport {
            deleted_images: 3,
            images_reclaimed: 10,
            containers_reclaimed: 5,
            ..Default::default()
        })
    }
}

#[async_trait]
impl ComposeRunner for World {
    async fn up(
        &self,
        service: &ServiceDefinition,
        injection: Option<Injection>,
        force_recreate: bool,
    ) -> Result<ComposeRun> {
        self.with(|s| {
            s.uploaded.push(injection);
            s.recreated.push(force_recreate);
            s.up_from.push(service.compose_path.clone());
        });
        let delay = self.with(|s| s.up_takes);
        tokio::time::sleep(delay).await;
        let failure = self
            .record(format!("up {}", service.name))
            .err()
            .map(|e| e.to_string());
        Ok(ComposeRun {
            output: self.with(|s| s.compose_output.clone()),
            failure,
        })
    }

    async fn run_hook(
        &self,
        _: &ServiceDefinition,
        _: Option<Injection>,
        target: &str,
        command: &[String],
    ) -> Result<ComposeRun> {
        let failure = self
            .record(format!("hook {target} {}", command.join(" ")))
            .err()
            .map(|e| e.to_string());
        Ok(ComposeRun {
            output: String::new(),
            failure,
        })
    }

    async fn down(&self, project: &str) -> Result<ComposeRun> {
        let failure = self
            .record(format!("down {project}"))
            .err()
            .map(|e| e.to_string());
        Ok(ComposeRun {
            output: String::new(),
            failure,
        })
    }

    async fn config_hashes(
        &self,
        service: &ServiceDefinition,
        injection: Option<Injection>,
    ) -> Result<BTreeMap<String, String>> {
        self.with(|s| s.uploaded.push(injection));
        self.record(format!("hashes {}", service.name))?;
        Ok(self.with(|s| s.hashes.clone()))
    }
}

#[async_trait]
impl SecretStore for World {
    async fn refresh(&self) -> Result<()> {
        self.record("vault refresh".into())
    }
    async fn item(&self, name: &str) -> Result<Option<VaultItem>> {
        self.record(format!("vault item {name}"))?;
        Ok(self.with(|s| s.vault.get(name).cloned()))
    }
}

#[async_trait]
impl SecretFiles for World {
    async fn variables(&self, directory: &str) -> Result<Vec<(String, String)>> {
        self.record(format!("decrypt {directory}"))?;
        Ok(self.with(|s| s.encrypted.get(directory).cloned().unwrap_or_default()))
    }
    async fn audit(&self, directory: &str) -> Result<Vec<SecretFileAudit>> {
        self.record(format!("audit {directory}"))?;
        let variables = self.with(|s| s.encrypted.get(directory).cloned().unwrap_or_default());
        if variables.is_empty() {
            return Ok(Vec::new());
        }
        Ok(vec![SecretFileAudit {
            file: "app.sops.env".into(),
            variables: variables.into_iter().map(|(name, _)| name).collect(),
            error: None,
        }])
    }
}

#[async_trait]
impl Notifier for World {
    async fn success(&self, message: &str) {
        let _ = self.record(format!("notify ok: {message}"));
    }
    async fn failure(&self, message: &str) {
        let _ = self.record(format!("notify error: {message}"));
    }
}

#[async_trait]
impl DeployHistory for World {
    async fn record(&self, record: &DeployRecord) -> Result<()> {
        self.record("history record".into())?;
        self.with(|s| s.records.push(record.clone()));
        Ok(())
    }
    async fn recent(&self, service: &str, limit: usize) -> Result<Vec<DeployRecord>> {
        Ok(self.with(|s| {
            s.records
                .iter()
                .rev()
                .filter(|r| r.service == service)
                .take(limit)
                .cloned()
                .collect()
        }))
    }
}

#[async_trait]
impl DeployedComposes for World {
    async fn save(&self, service: &str, deployed: &DeployedCompose) -> Result<()> {
        self.with(|s| s.deployed.insert(service.into(), deployed.clone()));
        Ok(())
    }
    async fn last(&self, service: &str) -> Result<Option<DeployedCompose>> {
        Ok(self.with(|s| s.deployed.get(service).cloned()))
    }
    async fn names(&self) -> Result<Vec<String>> {
        let mut names: Vec<String> = self.with(|s| s.deployed.keys().cloned().collect());
        names.sort();
        Ok(names)
    }
    async fn forget(&self, service: &str) -> Result<()> {
        self.with(|s| s.deployed.remove(service));
        Ok(())
    }
}

#[async_trait]
impl RetryQueue for World {
    async fn get(&self, service: &str) -> Result<Option<PendingRetry>> {
        Ok(self.with(|s| s.retries.iter().find(|r| r.service == service).cloned()))
    }
    async fn schedule(&self, retry: &PendingRetry) -> Result<()> {
        self.record(format!("retry schedule {}", retry.service))?;
        self.with(|s| {
            s.retries.retain(|r| r.service != retry.service);
            s.retries.push(retry.clone());
        });
        Ok(())
    }
    async fn clear(&self, service: &str) -> Result<()> {
        self.with(|s| s.retries.retain(|r| r.service != service));
        Ok(())
    }
    async fn due(&self, now: DateTime<Utc>) -> Result<Vec<PendingRetry>> {
        Ok(self.with(|s| s.retries.iter().filter(|r| r.due <= now).cloned().collect()))
    }
    async fn next_due(&self) -> Result<Option<DateTime<Utc>>> {
        Ok(self.with(|s| s.retries.iter().map(|r| r.due).min()))
    }
}

impl Clock for World {
    fn now(&self) -> DateTime<Utc> {
        self.with(|s| s.clock)
            .unwrap_or_else(|| "2026-03-10T09:08:07Z".parse().unwrap())
    }
}

pub fn secret(password: &str) -> VaultItem {
    VaultItem {
        password: Some(password.into()),
        ..Default::default()
    }
}

impl World {
    pub fn arc(&self) -> Arc<World> {
        Arc::new(self.clone())
    }

    pub fn deployer(&self) -> Arc<Deployer> {
        let migrator = Migrator::new(MigrationDeps {
            catalog: self.arc(),
            containers: self.arc(),
            control: self.arc(),
            workbench: self.arc(),
            directories: self.arc(),
            secrets: self.arc(),
            notifier: self.arc(),
            clock: self.arc(),
        });
        Arc::new(Deployer::new(DeployDeps {
            catalog: self.arc(),
            compose: self.arc(),
            secrets: self.arc(),
            files: self.arc(),
            notifier: self.arc(),
            migrator,
            git: self.arc(),
            history: self.arc(),
            deployed: self.arc(),
            retries: self.arc(),
            pauses: self.arc(),
            clock: self.arc(),
        }))
    }

    pub fn synchronizer(&self) -> Synchronizer {
        self.synchronizer_for(self.deployer())
    }

    /// For tests that also act on the deployer the synchronizer uses.
    pub fn synchronizer_for(&self, deployer: Arc<Deployer>) -> Synchronizer {
        Synchronizer::new(
            self.arc(),
            self.arc(),
            deployer,
            self.arc(),
            self.arc(),
            self.arc(),
            self.arc(),
        )
    }

    pub fn inspector(&self) -> Inspector {
        Inspector::new(self.arc(), self.arc(), self.arc(), self.arc(), self.arc())
    }

    pub fn statuses(&self) -> SyncStatuses {
        self.statuses_for(self.deployer())
    }

    pub fn statuses_for(&self, deployer: Arc<Deployer>) -> SyncStatuses {
        SyncStatuses::new(
            self.arc(),
            self.arc(),
            self.arc(),
            self.arc(),
            self.arc(),
            self.arc(),
            self.arc(),
            deployer,
            self.arc(),
        )
    }

    pub fn image_updates(&self) -> ImageUpdates {
        ImageUpdates::new(self.arc(), self.arc(), self.arc())
    }

    pub fn rollbacks(&self) -> Rollbacks {
        Rollbacks::new(
            self.arc(),
            self.arc(),
            self.arc(),
            self.arc(),
            self.deployer(),
            self.arc(),
            "/snapshots",
        )
    }

    /// A service that was deployed, whether or not it is still in Git.
    pub fn deployed_service(&self, name: &str, content: &str) {
        self.with(|s| {
            s.deployed.insert(
                name.into(),
                DeployedCompose {
                    commit: "abc123".into(),
                    content: content.into(),
                },
            )
        });
    }

    pub fn pruner(&self) -> Pruner {
        Pruner::new(
            self.arc(),
            self.arc(),
            self.arc(),
            self.arc(),
            self.arc(),
            self.arc(),
        )
    }

    pub fn healer(&self) -> Healer {
        let deployer = self.deployer();
        Healer::new(
            Arc::new(self.statuses_for(deployer.clone())),
            self.arc(),
            self.arc(),
            self.arc(),
            deployer,
            self.arc(),
        )
    }

    pub fn operator(&self) -> ContainerOperator {
        ContainerOperator::new(self.arc(), self.arc())
    }

    pub fn actions(&self) -> ActionRunner {
        ActionRunner::new(self.arc(), self.arc(), self.arc(), self.arc())
    }

    pub fn deploy_log(&self) -> DeployLog {
        DeployLog::new(self.arc(), self.arc(), self.arc())
    }

    pub fn backups(&self) -> Backups {
        Backups::new(self.arc(), self.arc(), self.arc())
    }
}

#[async_trait]
impl CommandRunner for World {
    async fn run(&self, directory: &str, command: &str) -> Result<ComposeRun> {
        self.record(format!("command {directory} {command}"))?;
        Ok(ComposeRun {
            output: self.with(|s| s.command_output.clone()),
            failure: self.with(|s| s.command_failure.clone()),
        })
    }
}

#[async_trait]
impl ActionLog for World {
    async fn record(&self, run: &ActionRun) -> Result<()> {
        self.with(|s| s.action_runs.push(run.clone()));
        Ok(())
    }
    async fn recent(&self, service: &str, limit: usize) -> Result<Vec<ActionRun>> {
        Ok(self.with(|s| {
            s.action_runs
                .iter()
                .rev()
                .filter(|r| r.service == service)
                .take(limit)
                .cloned()
                .collect()
        }))
    }
}
