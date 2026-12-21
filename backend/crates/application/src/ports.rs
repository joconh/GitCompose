//! Interfaces the use cases need from the outside world. Each is small so that
//! a consumer depends only on what it calls.

use std::collections::{BTreeMap, HashMap};

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use futures::stream::BoxStream;
use git_compose_domain::actions::{Action, ActionRun};
use git_compose_domain::container::ContainerSnapshot;
use git_compose_domain::deploy::DeployRecord;
use git_compose_domain::policy::ServiceOptions;
use git_compose_domain::secrets::VaultItem;
use git_compose_domain::system::{DiskUsage, PruneReport};

use crate::error::Result;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commit {
    pub hash: String,
    pub message: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Update {
    /// Paths changed by the update, relative to the repository root.
    pub changed_files: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
}

/// What the next update would bring in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Incoming {
    /// The commit the branch would move to.
    pub commit: Commit,
    pub changes: Vec<(String, ChangeKind)>,
    /// The upstream was rewritten, not just extended.
    pub rewritten: bool,
}

#[async_trait]
pub trait GitRepository: Send + Sync {
    /// Clones the repository if it is not there yet. True if it just did.
    async fn ensure_cloned(&self) -> Result<bool>;
    /// Fetches and fast-forwards. Fails rather than merging.
    async fn update(&self) -> Result<Update>;
    async fn head(&self) -> Result<Commit>;
    /// Fetches and says what an update would bring in, without applying it.
    /// `None` if there is nothing new.
    async fn incoming(&self) -> Result<Option<Incoming>>;
    /// Paths that differ between two commits, relative to the repository root.
    async fn changed_between(&self, from: &str, to: &str) -> Result<Vec<String>>;
    /// Writes the files of `directory` as they were at `commit` into `dest`,
    /// replacing what is there.
    async fn export(&self, commit: &str, directory: &str, dest: &str) -> Result<()>;
}

/// A service held at an earlier commit: nothing deploys it by itself until it
/// is resumed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pause {
    pub service: String,
    pub commit: String,
    pub since: DateTime<Utc>,
}

#[async_trait]
pub trait Pauses: Send + Sync {
    async fn pause(&self, pause: &Pause) -> Result<()>;
    async fn resume(&self, service: &str) -> Result<()>;
    async fn get(&self, service: &str) -> Result<Option<Pause>>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceDefinition {
    pub name: String,
    /// Relative to the repository root, `/` separated, empty for the root.
    pub directory: String,
    pub compose_path: String,
}

#[async_trait]
pub trait ServiceCatalog: Send + Sync {
    async fn list(&self) -> Result<Vec<ServiceDefinition>>;
    async fn read_compose(&self, service: &ServiceDefinition) -> Result<String>;
    /// The `image` of one entry under `services:` in the compose file.
    async fn image_of(&self, service: &ServiceDefinition, key: &str) -> Result<Option<String>>;
    /// The `image` of every entry under `services:`, in file order.
    async fn images(&self, service: &ServiceDefinition) -> Result<Vec<String>>;
    /// What the labels of the compose file ask of the agent.
    async fn options(&self, service: &ServiceDefinition) -> Result<ServiceOptions> {
        self.options_in(&self.read_compose(service).await?).await
    }
    /// The same, for a compose file that is no longer in the work tree.
    async fn options_in(&self, compose: &str) -> Result<ServiceOptions>;
    /// Files the compose file at `compose_path` uses from its own directory
    /// (relative bind mounts, `env_file`) that are not there. After an export
    /// of an old commit these are what Git did not have.
    async fn missing_local_files(&self, _compose_path: &str) -> Result<Vec<String>> {
        Ok(Vec::new())
    }
    /// Viewable files of the service directory, by relative path.
    async fn read_files(&self, service: &ServiceDefinition) -> Result<BTreeMap<String, String>>;
    /// The actions of the service's `actions.yml`. None if it has no such file.
    async fn read_actions(&self, service: &ServiceDefinition) -> Result<Vec<Action>>;
}

/// Runs a shell command for an action.
#[async_trait]
pub trait CommandRunner: Send + Sync {
    /// Runs `command` with a shell, in `directory` (relative to the root of
    /// the work tree). A command that fails, or takes too long, is reported
    /// in `failure`; `Err` is for a command that could not be started at all.
    async fn run(&self, directory: &str, command: &str) -> Result<ComposeRun>;
}

#[async_trait]
pub trait ActionLog: Send + Sync {
    async fn record(&self, run: &ActionRun) -> Result<()>;
    /// The latest runs of one service, newest first.
    async fn recent(&self, service: &str, limit: usize) -> Result<Vec<ActionRun>>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mount {
    /// Path on the host.
    pub source: String,
    /// Path inside the container.
    pub destination: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RuntimeContainer {
    pub id: String,
    pub name: String,
    pub image: String,
    pub created: String,
    pub ports: Vec<String>,
    pub labels: HashMap<String, String>,
    pub snapshot: ContainerSnapshot,
    pub mounts: Vec<Mount>,
    pub env: HashMap<String, String>,
    pub networks: Vec<String>,
}

#[async_trait]
pub trait ContainerQuery: Send + Sync {
    /// All containers, running or not, of a compose project.
    async fn in_project(&self, project: &str) -> Result<Vec<RuntimeContainer>>;
    /// Running containers carrying the label.
    async fn running_with_label(&self, key: &str, value: &str) -> Result<Vec<RuntimeContainer>>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContainerAction {
    Start,
    Stop,
    Restart,
}

/// Containers somebody stopped on purpose. Self-heal leaves them alone.
#[async_trait]
pub trait UserStops: Send + Sync {
    async fn mark(&self, container_id: &str) -> Result<()>;
    async fn clear(&self, container_id: &str) -> Result<()>;
    async fn stopped(&self) -> Result<std::collections::HashSet<String>>;
}

/// What the registry and the local Docker know about an image reference.
#[async_trait]
pub trait ImageRegistry: Send + Sync {
    /// The digests the local copy of the image is known by. Empty if it was
    /// never pulled.
    async fn local_digests(&self, reference: &str) -> Result<Vec<String>>;
    /// The digest the registry gives the reference now.
    async fn remote_digest(&self, reference: &str) -> Result<String>;
}

#[async_trait]
pub trait ContainerControl: Send + Sync {
    async fn perform(&self, container_id: &str, action: ContainerAction) -> Result<()>;
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StatsSample {
    pub cpu_percent: f64,
    pub memory: u64,
    pub memory_limit: u64,
}

#[async_trait]
pub trait ContainerStreams: Send + Sync {
    async fn logs(&self, container_id: &str) -> Result<BoxStream<'static, Result<String>>>;
    async fn stats(&self, container_id: &str) -> Result<BoxStream<'static, Result<StatsSample>>>;
}

#[async_trait]
pub trait SystemMaintenance: Send + Sync {
    async fn disk_usage(&self) -> Result<DiskUsage>;
    async fn prune(&self, include_volumes: bool) -> Result<PruneReport>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContainerSpec {
    pub name: String,
    pub image: String,
    pub env: Vec<(String, String)>,
    pub mounts: Vec<Mount>,
    pub network: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExecOutput {
    pub exit_code: i64,
    pub stderr: String,
}

/// A command run inside an existing container, without a shell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exec {
    pub container: String,
    pub argv: Vec<String>,
    pub env: Vec<(String, String)>,
}

/// Short lived containers and commands, used while migrating a database.
#[async_trait]
pub trait ContainerWorkbench: Send + Sync {
    async fn run(&self, spec: &ContainerSpec) -> Result<()>;
    /// Stops and removes; succeeds if there is no such container.
    async fn discard(&self, name: &str) -> Result<()>;
    async fn exec(&self, command: &Exec) -> Result<ExecOutput>;
    /// Streams the stdout of `from` into the stdin of `to`.
    /// Fails if `from` exits non-zero; returns the outcome of `to`.
    async fn pipe(&self, from: &Exec, to: &Exec) -> Result<ExecOutput>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectoryEntry {
    pub name: String,
    /// Human readable, for example `12M`.
    pub size: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiskSpace {
    pub used_kib: u64,
    pub free_kib: u64,
}

/// Directories on the Docker host, which the agent cannot reach directly.
#[async_trait]
pub trait HostDirectories: Send + Sync {
    /// Names of every directory directly inside `parent`.
    async fn names(&self, parent: &str) -> Result<Vec<String>>;
    /// Size of `parent/name` and free space where it lives.
    async fn usage(&self, parent: &str, name: &str) -> Result<DiskSpace>;
    async fn list(&self, parent: &str) -> Result<Vec<DirectoryEntry>>;
    async fn create_empty(&self, parent: &str, name: &str) -> Result<()>;
    async fn rename(&self, parent: &str, from: &str, to: &str) -> Result<()>;
    async fn remove(&self, parent: &str, name: &str) -> Result<()>;
}

/// A compose file whose secrets are passed as environment variables.
#[derive(Clone, PartialEq, Eq)]
pub struct Injection {
    /// Replaces the file on disk. Holds references, never secrets.
    pub content: String,
    /// Set for the `docker compose` process only.
    pub variables: Vec<(String, String)>,
}

impl std::fmt::Debug for Injection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let names: Vec<_> = self.variables.iter().map(|(name, _)| name).collect();
        f.debug_struct("Injection")
            .field("content", &self.content)
            .field("variables", &names)
            .finish()
    }
}

/// What `docker compose up` did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ComposeRun {
    /// Everything it printed. May echo secrets: scrub it before it is kept.
    pub output: String,
    /// Why it failed, in words that are safe to send out. `None` if it worked.
    pub failure: Option<String>,
}

#[async_trait]
pub trait ComposeRunner: Send + Sync {
    /// `docker compose up`, with `injection` applied for the duration of the
    /// call. An error means it could not be run at all; a run that failed is
    /// reported in the result, with its output.
    ///
    /// `force_recreate` replaces the containers even if their definition is
    /// unchanged, which is the only way a changed mounted file takes effect.
    async fn up(
        &self,
        service: &ServiceDefinition,
        injection: Option<Injection>,
        force_recreate: bool,
    ) -> Result<ComposeRun>;

    /// Runs `command` in a fresh container of the compose service `target`,
    /// with `injection` applied like for `up`. Containers it starts are not
    /// kept, and the service's dependencies are not started.
    async fn run_hook(
        &self,
        service: &ServiceDefinition,
        injection: Option<Injection>,
        target: &str,
        command: &[String],
    ) -> Result<ComposeRun>;

    /// `docker compose down` for a project by name, which needs no compose
    /// file. It never removes volumes.
    async fn down(&self, project: &str) -> Result<ComposeRun>;

    /// The hash Compose would give each of the service's containers, by
    /// Compose service name. It covers the resolved configuration, secrets
    /// included, so `injection` must be the one `up` would get.
    async fn config_hashes(
        &self,
        service: &ServiceDefinition,
        injection: Option<Injection>,
    ) -> Result<std::collections::BTreeMap<String, String>>;
}

#[async_trait]
pub trait SecretStore: Send + Sync {
    /// Makes sure the vault is unlocked and up to date.
    async fn refresh(&self) -> Result<()>;
    async fn item(&self, name: &str) -> Result<Option<VaultItem>>;
}

/// Values kept encrypted in Git, next to the compose file.
#[async_trait]
pub trait SecretFiles: Send + Sync {
    /// The variables in the encrypted files of a service directory (relative
    /// to the work tree). Empty if the directory has none.
    async fn variables(&self, directory: &str) -> Result<Vec<(String, String)>>;
    /// Each encrypted file of the directory, checked by decrypting it. A file
    /// that cannot be read is reported, not an error. Never carries values.
    async fn audit(&self, directory: &str) -> Result<Vec<SecretFileAudit>>;
}

/// What decrypting one encrypted file showed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretFileAudit {
    pub file: String,
    /// Names only, sorted.
    pub variables: Vec<String>,
    pub error: Option<String>,
}

#[async_trait]
pub trait Notifier: Send + Sync {
    /// Best effort: delivery problems must not fail the operation.
    async fn success(&self, message: &str);
    async fn failure(&self, message: &str);
}

/// What was deployed, kept across restarts.
/// The compose file of the last successful deploy, as written in Git, with
/// placeholders where the secrets go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeployedCompose {
    pub commit: String,
    pub content: String,
}

#[async_trait]
pub trait DeployedComposes: Send + Sync {
    async fn save(&self, service: &str, deployed: &DeployedCompose) -> Result<()>;
    async fn last(&self, service: &str) -> Result<Option<DeployedCompose>>;
    /// Every service that was deployed and not forgotten.
    async fn names(&self) -> Result<Vec<String>>;
    async fn forget(&self, service: &str) -> Result<()>;
}

#[async_trait]
pub trait DeployHistory: Send + Sync {
    async fn record(&self, record: &DeployRecord) -> Result<()>;
    /// The latest deploys of one service, newest first.
    async fn recent(&self, service: &str, limit: usize) -> Result<Vec<DeployRecord>>;
}

/// A deploy that failed and will be tried again, or (with no failures) one
/// that a sync owes: it is queued before it runs, so a crash does not lose it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingRetry {
    pub service: String,
    /// Failures in a row so far.
    pub failures: u32,
    pub due: DateTime<Utc>,
    /// The deploy that failed was to recreate the containers, and the retry
    /// must too: nothing else would apply what changed.
    pub recreate: bool,
}

/// Retries waiting for their time, kept across restarts. One per service.
#[async_trait]
pub trait RetryQueue: Send + Sync {
    async fn get(&self, service: &str) -> Result<Option<PendingRetry>>;
    /// Replaces any retry the service already has.
    async fn schedule(&self, retry: &PendingRetry) -> Result<()>;
    async fn clear(&self, service: &str) -> Result<()>;
    /// Those whose time has come, the earliest first.
    async fn due(&self, now: DateTime<Utc>) -> Result<Vec<PendingRetry>>;
    /// The earliest time of all, if any is waiting.
    async fn next_due(&self) -> Result<Option<DateTime<Utc>>>;
}

pub trait Clock: Send + Sync {
    fn now(&self) -> DateTime<Utc>;
}

/// A user to be stored.
#[derive(Debug, Clone)]
pub struct NewUser {
    pub username: String,
    pub role: git_compose_domain::user::Role,
    pub source: git_compose_domain::user::Source,
    /// Only for local users.
    pub password_hash: Option<String>,
    /// The identity provider's id for the person, for OIDC users.
    pub oidc_subject: Option<String>,
    pub email: Option<String>,
    pub must_change: bool,
}

#[async_trait]
pub trait UserStore: Send + Sync {
    /// `Error::Invalid` if the username is taken (names compare without case).
    async fn create(
        &self,
        user: &NewUser,
        at: DateTime<Utc>,
    ) -> Result<git_compose_domain::user::User>;
    async fn get(&self, id: i64) -> Result<Option<git_compose_domain::user::User>>;
    /// The user and the hash of the password, if it has one.
    async fn find(
        &self,
        username: &str,
    ) -> Result<Option<(git_compose_domain::user::User, Option<String>)>>;
    async fn find_subject(&self, subject: &str) -> Result<Option<git_compose_domain::user::User>>;
    async fn list(&self) -> Result<Vec<git_compose_domain::user::User>>;
    async fn set_role(&self, id: i64, role: git_compose_domain::user::Role) -> Result<()>;
    async fn set_email(&self, id: i64, email: Option<&str>) -> Result<()>;
    async fn set_disabled(&self, id: i64, disabled: bool) -> Result<()>;
    async fn set_password(&self, id: i64, hash: &str, must_change: bool) -> Result<()>;
    async fn delete(&self, id: i64) -> Result<()>;
    async fn touch_login(&self, id: i64, at: DateTime<Utc>) -> Result<()>;
    /// Enabled administrators, to keep the last one.
    async fn enabled_admins(&self) -> Result<usize>;
}

#[async_trait]
pub trait PasswordHasher: Send + Sync {
    async fn hash(&self, password: &str) -> Result<String>;
    async fn verify(&self, password: &str, hash: &str) -> bool;
}

/// Something someone did, kept for the administrators.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditEntry {
    pub at: DateTime<Utc>,
    pub actor: String,
    pub action: String,
    pub target: String,
    /// `ok` or `failed`.
    pub outcome: String,
}

#[async_trait]
pub trait AuditLog: Send + Sync {
    async fn record(&self, entry: &AuditEntry) -> Result<()>;
    /// Newest first.
    async fn recent(&self, limit: usize) -> Result<Vec<AuditEntry>>;
}
