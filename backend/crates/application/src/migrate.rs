//! Blue/green database migration: dump the running ("blue") server into a new
//! major version ("green") and swap their data directories.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use git_compose_domain::backup::BackupName;
use git_compose_domain::files::is_within;
use git_compose_domain::migration::{
    LABEL_DEPENDS_ON, MigrationPolicy, Recovery, has_room_for_copy, needs_migration, recovery_for,
    temp_name, unexpected_restore_errors,
};
use git_compose_domain::secrets::inject;

use crate::error::{Error, Result};
use crate::ports::*;
use crate::project_name;

const READY_ATTEMPTS: u32 = 60;
const READY_INTERVAL: Duration = Duration::from_secs(2);
const LABEL_COMPOSE_SERVICE: &str = "com.docker.compose.service";

/// What differs between database engines.
pub trait DatabaseDriver: Send + Sync {
    /// Value of the `gitcompose.migration.driver` label.
    fn name(&self) -> &'static str;
    /// Where inside the container the server keeps its data.
    fn data_path(&self, blue: &HashMap<String, String>) -> String;
    /// Environment of the new server, derived from the old one.
    fn environment(&self, blue: &HashMap<String, String>) -> Vec<(String, String)>;
    fn ready(&self, green: &str, blue: &HashMap<String, String>) -> Exec;
    fn dump(&self, blue: &str, dump_user: &str) -> Exec;
    fn restore(&self, green: &str, blue: &HashMap<String, String>) -> Exec;
    /// Problems in the restore output that mean data may be missing.
    fn restore_errors(&self, stderr: &str, blue: &HashMap<String, String>) -> Vec<String>;
}

pub struct PostgresDriver;

struct PostgresIdentity<'a> {
    user: &'a str,
    password: &'a str,
    database: &'a str,
}

impl<'a> PostgresIdentity<'a> {
    fn of(env: &'a HashMap<String, String>) -> Self {
        let user = env.get("POSTGRES_USER").map_or("postgres", String::as_str);
        Self {
            user,
            password: env.get("POSTGRES_PASSWORD").map_or("", String::as_str),
            database: env.get("POSTGRES_DB").map_or(user, String::as_str),
        }
    }
}

fn exec(container: &str, argv: &[&str], env: Vec<(String, String)>) -> Exec {
    Exec {
        container: container.into(),
        argv: argv.iter().map(|a| a.to_string()).collect(),
        env,
    }
}

impl DatabaseDriver for PostgresDriver {
    fn name(&self) -> &'static str {
        "postgres"
    }

    fn data_path(&self, blue: &HashMap<String, String>) -> String {
        blue.get("PGDATA")
            .map_or(
                git_compose_domain::migration::DEFAULT_VOLUME_PATH,
                String::as_str,
            )
            .to_string()
    }

    fn environment(&self, blue: &HashMap<String, String>) -> Vec<(String, String)> {
        let identity = PostgresIdentity::of(blue);
        let data = self.data_path(blue);
        [
            ("POSTGRES_USER", identity.user),
            ("POSTGRES_PASSWORD", identity.password),
            ("POSTGRES_DB", identity.database),
            ("PGDATA", data.as_str()),
        ]
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .to_vec()
    }

    fn ready(&self, green: &str, blue: &HashMap<String, String>) -> Exec {
        // Over TCP: the temporary server used during initialisation only
        // listens on the socket.
        let user = PostgresIdentity::of(blue).user;
        exec(
            green,
            &["pg_isready", "-h", "127.0.0.1", "-U", user],
            Vec::new(),
        )
    }

    fn dump(&self, blue: &str, dump_user: &str) -> Exec {
        exec(blue, &["pg_dumpall", "-U", dump_user], Vec::new())
    }

    fn restore(&self, green: &str, blue: &HashMap<String, String>) -> Exec {
        let identity = PostgresIdentity::of(blue);
        exec(
            green,
            &["psql", "-X", "-U", identity.user, "-d", "postgres"],
            vec![("PGPASSWORD".into(), identity.password.into())],
        )
    }

    fn restore_errors(&self, stderr: &str, blue: &HashMap<String, String>) -> Vec<String> {
        let identity = PostgresIdentity::of(blue);
        unexpected_restore_errors(stderr, identity.user, identity.database)
    }
}

pub struct MigrationDeps {
    pub catalog: Arc<dyn ServiceCatalog>,
    pub containers: Arc<dyn ContainerQuery>,
    pub control: Arc<dyn ContainerControl>,
    pub workbench: Arc<dyn ContainerWorkbench>,
    pub directories: Arc<dyn HostDirectories>,
    pub secrets: Arc<dyn SecretStore>,
    pub notifier: Arc<dyn Notifier>,
    pub clock: Arc<dyn Clock>,
}

pub struct MigrationPlan {
    driver: Arc<dyn DatabaseDriver>,
    blue: RuntimeContainer,
    new_image: String,
    dump_user: String,
    data: DataDirectory,
}

/// A data directory on the host, split so siblings can be addressed.
pub(crate) struct DataDirectory {
    pub parent: String,
    pub name: String,
}

impl DataDirectory {
    pub(crate) fn parse(path: &str) -> Option<Self> {
        let (parent, name) = path.trim_end_matches('/').rsplit_once('/')?;
        (!name.is_empty()).then(|| Self {
            parent: if parent.is_empty() { "/" } else { parent }.to_string(),
            name: name.to_string(),
        })
    }

    fn path_of(&self, name: &str) -> String {
        format!("{}/{name}", self.parent.trim_end_matches('/'))
    }
}

/// Only the volume's host directory is swapped. Data kept anywhere else would
/// not be carried over, and the database would come up empty.
fn ensure_data_is_in_volume(data_path: &str, volume_path: &str, mounts: &[Mount]) -> Result<()> {
    // The deepest mount containing the data is the one that stores it.
    let stored_in = mounts
        .iter()
        .filter(|m| is_within(data_path, &m.destination))
        .max_by_key(|m| m.destination.trim_end_matches('/').len());
    if is_within(data_path, volume_path) && stored_in.is_some_and(|m| m.destination == volume_path)
    {
        return Ok(());
    }
    Err(Error::Invalid(format!(
        "Refusing to migrate: PGDATA ({data_path}) is not stored in the volume mounted at \
         {volume_path}. Fix PGDATA or gitcompose.migration.volume_path."
    )))
}

pub struct Migrator {
    deps: MigrationDeps,
    drivers: Vec<Arc<dyn DatabaseDriver>>,
}

impl Migrator {
    pub fn new(deps: MigrationDeps) -> Self {
        Self {
            deps,
            drivers: vec![Arc::new(PostgresDriver)],
        }
    }

    /// Decides whether deploying `service` requires migrating a database.
    /// Reads only; nothing is changed.
    pub async fn plan(&self, service: &ServiceDefinition) -> Result<Option<MigrationPlan>> {
        let containers = self
            .deps
            .containers
            .in_project(&project_name(&service.name))
            .await?;
        let Some((blue, policy)) = containers
            .into_iter()
            .filter(|c| c.snapshot.state == "running")
            .find_map(|c| MigrationPolicy::from_labels(&c.labels).map(|p| (c, p)))
        else {
            return Ok(None);
        };
        let Some(key) = blue.labels.get(LABEL_COMPOSE_SERVICE) else {
            return Ok(None);
        };
        let Some(new_image) = self.deps.catalog.image_of(service, key).await? else {
            return Ok(None);
        };
        if !needs_migration(&blue.image, &new_image) {
            return Ok(None);
        }

        let driver = self
            .drivers
            .iter()
            .find(|d| d.name() == policy.driver)
            .cloned()
            .ok_or_else(|| {
                Error::Invalid(format!("Unsupported migration driver: {}", policy.driver))
            })?;
        let volume_path = self.resolve(&policy.volume_path).await?;
        let dump_user = self.resolve(&policy.user).await?;
        let data = blue
            .mounts
            .iter()
            .find(|m| m.destination == volume_path)
            .and_then(|m| DataDirectory::parse(&m.source))
            .ok_or_else(|| Error::Invalid(format!("No host path for volume {volume_path}")))?;
        ensure_data_is_in_volume(&driver.data_path(&blue.env), &volume_path, &blue.mounts)?;

        Ok(Some(MigrationPlan {
            driver,
            blue,
            new_image,
            dump_user,
            data,
        }))
    }

    /// Repairs what an interrupted migration left behind. Must run before the
    /// service is brought up: with the data directory missing, Docker would
    /// create an empty one and the database would start without its data.
    pub async fn recover(&self, service: &ServiceDefinition) -> Result<()> {
        let containers = self
            .deps
            .containers
            .in_project(&project_name(&service.name))
            .await?;
        let Some((blue, policy)) = containers
            .into_iter()
            .find_map(|c| MigrationPolicy::from_labels(&c.labels).map(|p| (c, p)))
        else {
            return Ok(());
        };
        let volume_path = self.resolve(&policy.volume_path).await?;
        let Some(data) = blue
            .mounts
            .iter()
            .find(|m| m.destination == volume_path)
            .and_then(|m| DataDirectory::parse(&m.source))
        else {
            return Ok(());
        };

        let directories = &self.deps.directories;
        let names = directories.names(&data.parent).await?;
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let (parent, name) = (&data.parent, &data.name);
        let temp = temp_name(name);
        let message = match recovery_for(name, &names) {
            Recovery::Nothing => return Ok(()),
            Recovery::CompleteSwap => {
                directories.rename(parent, &temp, name).await?;
                format!(
                    "completed an interrupted migration of `{}`: the new data is in place",
                    service.name
                )
            }
            Recovery::RestoreBackup(backup) => {
                directories.rename(parent, &backup, name).await?;
                format!(
                    "rolled back an interrupted migration of `{}`: restored {backup}",
                    service.name
                )
            }
            Recovery::DiscardTemp => {
                let green = format!("{}_green_migration", blue.name);
                self.deps.workbench.discard(&green).await?;
                directories.remove(parent, &temp).await?;
                format!(
                    "removed the unfinished copy of an interrupted migration of `{}`",
                    service.name
                )
            }
        };
        tracing::warn!("{message}");
        self.deps
            .notifier
            .success(&format!("⚠️ Recovery: {message}."))
            .await;
        Ok(())
    }

    /// Labels may contain secret placeholders.
    async fn resolve(&self, value: &str) -> Result<String> {
        let mut items = HashMap::new();
        for placeholder in git_compose_domain::secrets::find_placeholders(value) {
            if let Some(item) = self.deps.secrets.item(&placeholder.item).await? {
                items.insert(placeholder.item, item);
            }
        }
        inject(value, |p| {
            items.get(&p.item)?.field(&p.field).map(str::to_string)
        })
        .map_err(|_| Error::Invalid("Unresolved secret in a migration label".into()))
    }

    pub async fn run(&self, plan: &MigrationPlan) -> Result<()> {
        self.deps
            .notifier
            .success(&format!(
                "⚠️ Major Upgrade Detected: {} -> {}\nStarting Migration...",
                plan.blue.image, plan.new_image
            ))
            .await;
        let result = self.migrate(plan).await;
        if let Err(error) = &result {
            self.deps
                .notifier
                .failure(&format!("❌ Migration failed. Deploy aborted.\n{error}"))
                .await;
        }
        result
    }

    async fn migrate(&self, plan: &MigrationPlan) -> Result<()> {
        // Before anything is stopped.
        self.ensure_room(plan).await?;
        let mut dependents = self
            .deps
            .containers
            .running_with_label(LABEL_DEPENDS_ON, &plan.blue.name)
            .await?;
        // Anything else of the project may write too, without declaring it:
        // what it writes between the dump and the swap would be lost.
        let project = plan
            .blue
            .labels
            .get("com.docker.compose.project")
            .cloned()
            .unwrap_or_default();
        let others = if project.is_empty() {
            Vec::new()
        } else {
            self.deps.containers.in_project(&project).await?
        };
        for other in others {
            if other.snapshot.state == "running"
                && other.id != plan.blue.id
                && !dependents.iter().any(|d| d.id == other.id)
            {
                dependents.push(other);
            }
        }

        let result = self
            .migrate_with_dependents_stopped(plan, &dependents)
            .await;

        // Dependents come back whether or not the migration worked.
        for dependent in &dependents {
            if let Err(error) = self.start(&dependent.id).await {
                tracing::error!(container = %dependent.name, %error, "could not restart");
            }
        }
        result
    }

    async fn ensure_room(&self, plan: &MigrationPlan) -> Result<()> {
        let space = self
            .deps
            .directories
            .usage(&plan.data.parent, &plan.data.name)
            .await?;
        if has_room_for_copy(space.used_kib, space.free_kib) {
            return Ok(());
        }
        Err(Error::Invalid(format!(
            "Not enough disk space to migrate: the data takes {} MiB and {} MiB are free \
             (a copy plus 20% is needed).",
            space.used_kib / 1024,
            space.free_kib / 1024
        )))
    }

    async fn migrate_with_dependents_stopped(
        &self,
        plan: &MigrationPlan,
        dependents: &[RuntimeContainer],
    ) -> Result<()> {
        for dependent in dependents {
            self.stop(&dependent.id).await?;
        }

        let temp = temp_name(&plan.data.name);
        let green = format!("{}_green_migration", plan.blue.name);

        let copied = self.copy_into_green(plan, &green, &temp).await;
        if let Err(error) = self.deps.workbench.discard(&green).await {
            tracing::warn!(%green, %error, "could not remove the temporary server");
        }
        let swapped = match copied {
            Ok(()) => self.swap(plan, &temp).await,
            Err(error) => Err(error),
        };
        if swapped.is_err()
            && let Err(error) = self.deps.directories.remove(&plan.data.parent, &temp).await
        {
            tracing::warn!(%temp, %error, "could not remove temporary data");
        }
        swapped
    }

    async fn copy_into_green(&self, plan: &MigrationPlan, green: &str, temp: &str) -> Result<()> {
        let MigrationDeps {
            workbench,
            directories,
            ..
        } = &self.deps;
        let parent = &plan.data.parent;

        workbench.discard(green).await?;
        directories.remove(parent, temp).await?;
        directories.create_empty(parent, temp).await?;

        let destination = plan
            .blue
            .mounts
            .iter()
            .find(|m| plan.data.path_of(&plan.data.name) == m.source.trim_end_matches('/'))
            .map(|m| m.destination.clone())
            .ok_or_else(|| Error::Invalid("The data volume disappeared".into()))?;
        workbench
            .run(&ContainerSpec {
                name: green.into(),
                image: plan.new_image.clone(),
                env: plan.driver.environment(&plan.blue.env),
                mounts: vec![Mount {
                    source: plan.data.path_of(temp),
                    destination,
                }],
                network: plan.blue.networks.first().cloned(),
            })
            .await?;
        self.wait_until_ready(plan, green).await?;

        let output = workbench
            .pipe(
                &plan.driver.dump(&plan.blue.name, &plan.dump_user),
                &plan.driver.restore(green, &plan.blue.env),
            )
            .await?;
        let errors = plan.driver.restore_errors(&output.stderr, &plan.blue.env);
        if output.exit_code != 0 || !errors.is_empty() {
            return Err(Error::External(format!(
                "Restore failed (exit {}): {}",
                output.exit_code,
                errors.join("; ")
            )));
        }
        Ok(())
    }

    async fn wait_until_ready(&self, plan: &MigrationPlan, green: &str) -> Result<()> {
        let probe = plan.driver.ready(green, &plan.blue.env);
        for _ in 0..READY_ATTEMPTS {
            if self.deps.workbench.exec(&probe).await?.exit_code == 0 {
                return Ok(());
            }
            tokio::time::sleep(READY_INTERVAL).await;
        }
        Err(Error::External("Timeout waiting for the new server".into()))
    }

    /// Stops blue and puts the new data in its place, keeping the old as backup.
    async fn swap(&self, plan: &MigrationPlan, temp: &str) -> Result<()> {
        let DataDirectory { parent, name } = &plan.data;
        let backup = BackupName::new(name, self.deps.clock.now());
        let directories = &self.deps.directories;

        self.stop(&plan.blue.id).await?;
        let moved = match directories.rename(parent, name, backup.as_str()).await {
            Err(error) => Err(error),
            Ok(()) => match directories.rename(parent, temp, name).await {
                Ok(()) => Ok(()),
                Err(error) => {
                    directories.rename(parent, backup.as_str(), name).await?;
                    Err(error)
                }
            },
        };
        if moved.is_err() {
            self.start(&plan.blue.id).await?;
        }
        moved
    }

    async fn start(&self, id: &str) -> Result<()> {
        self.deps.control.perform(id, ContainerAction::Start).await
    }

    async fn stop(&self, id: &str) -> Result<()> {
        self.deps.control.perform(id, ContainerAction::Stop).await
    }
}
