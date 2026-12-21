//! The wire format, kept apart from application types.

use chrono::{DateTime, SecondsFormat, Utc};
use git_compose_application::ports::StatsSample;
use git_compose_application::{
    Backup, ComposeDiff, ContainerView, Outcome, Plan, SecretAudit, SecretFileView, ServiceSync,
    ServiceUpdate, ServiceView, SyncStatus,
};
use git_compose_domain::actions::{Action, ActionRun};
use git_compose_domain::deploy::DeployRecord;
use git_compose_domain::system::{DiskUsage, PruneReport, ResourceUsage};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

pub(super) fn timestamp(date: DateTime<Utc>) -> String {
    date.to_rfc3339_opts(SecondsFormat::Millis, true)
}

#[derive(Serialize, ToSchema)]
pub struct CommitDto {
    hash: String,
    message: String,
}

#[derive(Serialize, ToSchema)]
pub struct StatusDto {
    /// Version of the agent.
    version: String,
    is_running: bool,
    last_sync: Option<String>,
    last_commit: Option<CommitDto>,
}

impl From<SyncStatus> for StatusDto {
    fn from(status: SyncStatus) -> Self {
        Self {
            version: env!("CARGO_PKG_VERSION").into(),
            is_running: status.is_running,
            last_sync: status.last_sync.map(timestamp),
            last_commit: status.commit.map(|c| CommitDto {
                hash: c.hash,
                message: c.message,
            }),
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct PlannedServiceDto {
    name: String,
    /// `deploy`, `recreate` (a mounted file changed), `new`, `removed`,
    /// `held_manual` or `held_paused`. Only the first two and `new` deploy.
    action: &'static str,
    /// The changed files that concern the service.
    files: Vec<String>,
}

/// What the next sync would do. Nothing has been changed.
#[derive(Serialize, ToSchema)]
pub struct SyncPreviewDto {
    /// Git has nothing new.
    up_to_date: bool,
    from: Option<CommitDto>,
    to: Option<CommitDto>,
    /// The upstream was rewritten: the clone would be reset to it.
    rewritten: bool,
    services: Vec<PlannedServiceDto>,
}

impl From<Option<Plan>> for SyncPreviewDto {
    fn from(plan: Option<Plan>) -> Self {
        let Some(plan) = plan else {
            return Self {
                up_to_date: true,
                from: None,
                to: None,
                rewritten: false,
                services: Vec::new(),
            };
        };
        let commit = |c: git_compose_application::ports::Commit| CommitDto {
            hash: c.hash,
            message: c.message,
        };
        Self {
            up_to_date: false,
            from: Some(commit(plan.from)),
            to: Some(commit(plan.to)),
            rewritten: plan.rewritten,
            services: plan
                .services
                .into_iter()
                .map(|s| PlannedServiceDto {
                    name: s.name,
                    action: match s.outcome {
                        Outcome::Deploy { recreate: false } => "deploy",
                        Outcome::Deploy { recreate: true } => "recreate",
                        Outcome::New => "new",
                        Outcome::Removed => "removed",
                        Outcome::HeldManual => "held_manual",
                        Outcome::HeldPaused => "held_paused",
                    },
                    files: s.files,
                })
                .collect(),
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct HealthDto {
    status: &'static str,
}

impl HealthDto {
    pub fn ok() -> Self {
        Self { status: "ok" }
    }
}

#[derive(Serialize, ToSchema)]
pub struct ServiceDto {
    name: String,
    status: String,
    last_updated: Option<String>,
}

impl From<ServiceView> for ServiceDto {
    fn from(view: ServiceView) -> Self {
        Self {
            name: view.name,
            status: view.state.as_str().into(),
            last_updated: view.last_started.map(timestamp),
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct ServiceSyncDto {
    name: String,
    /// `synced`, `out_of_sync`, `failed`, `progressing` or `unknown`.
    state: String,
    /// `automatic` or `manual`.
    policy: String,
    /// The commit the service is paused at after a rollback, if it is.
    paused_at: Option<String>,
    /// The configuration differs although nothing in Git changed, most likely
    /// because a secret changed in the vault.
    secrets_changed: bool,
}

#[derive(Serialize, ToSchema)]
pub struct ImageUpdateDto {
    service: String,
    /// Image references with a newer digest in the registry.
    images: Vec<String>,
}

impl From<ServiceUpdate> for ImageUpdateDto {
    fn from(update: ServiceUpdate) -> Self {
        Self {
            service: update.service,
            images: update.images,
        }
    }
}

#[derive(Deserialize, ToSchema)]
pub struct RollbackRequest {
    /// A commit the service was successfully deployed at.
    pub commit: String,
}

impl From<ServiceSync> for ServiceSyncDto {
    fn from(sync: ServiceSync) -> Self {
        Self {
            name: sync.name,
            state: sync.state.as_str().into(),
            policy: sync.policy.as_str().into(),
            paused_at: sync.paused,
            secrets_changed: sync.secrets_changed,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct ContainerDto {
    id: String,
    name: String,
    status: String,
    state: String,
    uptime: String,
    image: String,
    created: String,
    ports: String,
    migration_enabled: bool,
}

impl From<ContainerView> for ContainerDto {
    fn from(c: ContainerView) -> Self {
        Self {
            id: c.id,
            name: c.name,
            status: c.status,
            state: c.state,
            uptime: c.uptime,
            image: c.image,
            created: c.created,
            ports: c.ports,
            migration_enabled: c.migration_enabled,
        }
    }
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum SecretStatus {
    Found,
    Missing,
}

#[derive(Serialize, ToSchema)]
pub struct SecretDto {
    placeholder: String,
    item_id: String,
    field: String,
    status: SecretStatus,
    error: Option<String>,
}

impl From<SecretAudit> for SecretDto {
    fn from(audit: SecretAudit) -> Self {
        Self {
            placeholder: audit.placeholder.to_string(),
            item_id: audit.placeholder.item,
            field: audit.placeholder.field,
            status: if audit.found {
                SecretStatus::Found
            } else {
                SecretStatus::Missing
            },
            error: audit.error,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct SecretVariableDto {
    name: String,
    used: bool,
}

#[derive(Serialize, ToSchema)]
pub struct SecretFileDto {
    file: String,
    variables: Vec<SecretVariableDto>,
    error: Option<String>,
}

impl From<SecretFileView> for SecretFileDto {
    fn from(view: SecretFileView) -> Self {
        Self {
            file: view.file,
            variables: view
                .variables
                .into_iter()
                .map(|v| SecretVariableDto {
                    name: v.name,
                    used: v.used,
                })
                .collect(),
            error: view.error,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct ActionDto {
    name: String,
    icon: Option<String>,
    /// blue, green, red, yellow, orange, indigo, purple, pink or gray.
    color: String,
    confirm: bool,
    description: Option<String>,
}

impl From<Action> for ActionDto {
    fn from(a: Action) -> Self {
        Self {
            name: a.name,
            icon: a.icon,
            color: a.color.as_str().into(),
            confirm: a.confirm,
            description: a.description,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct ActionRunDto {
    action: String,
    started_at: String,
    finished_at: String,
    /// `succeeded` or `failed`.
    outcome: String,
    output: String,
}

impl From<ActionRun> for ActionRunDto {
    fn from(r: ActionRun) -> Self {
        Self {
            action: r.action,
            started_at: timestamp(r.started_at),
            finished_at: timestamp(r.finished_at),
            outcome: r.outcome.as_str().into(),
            output: r.output,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct BackupDto {
    name: String,
    size: String,
    date: String,
}

impl From<Backup> for BackupDto {
    fn from(b: Backup) -> Self {
        Self {
            name: b.name,
            size: b.size,
            date: b.date,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct UsageDto {
    count: u64,
    bytes: u64,
}

impl From<ResourceUsage> for UsageDto {
    fn from(u: ResourceUsage) -> Self {
        Self {
            count: u.count,
            bytes: u.bytes,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct DiskUsageDto {
    images: UsageDto,
    containers: UsageDto,
    volumes: UsageDto,
}

impl From<DiskUsage> for DiskUsageDto {
    fn from(u: DiskUsage) -> Self {
        Self {
            images: u.images.into(),
            containers: u.containers.into(),
            volumes: u.volumes.into(),
        }
    }
}

#[derive(Default, Deserialize, ToSchema)]
pub struct PruneRequest {
    /// Also delete unused volumes. Their data cannot be recovered.
    #[serde(default)]
    pub include_volumes: bool,
}

#[derive(Serialize, ToSchema)]
pub struct PruneDto {
    reclaimed_bytes: u64,
    deleted_images: u64,
    deleted_containers: u64,
    deleted_networks: u64,
    deleted_volumes: u64,
    build_cache_bytes: u64,
}

impl From<PruneReport> for PruneDto {
    fn from(r: PruneReport) -> Self {
        Self {
            reclaimed_bytes: r.total_reclaimed(),
            deleted_images: r.deleted_images,
            deleted_containers: r.deleted_containers,
            deleted_networks: r.deleted_networks,
            deleted_volumes: r.deleted_volumes,
            build_cache_bytes: r.build_cache_reclaimed,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct StatsDto {
    cpu: f64,
    memory: u64,
    memory_limit: u64,
}

impl From<StatsSample> for StatsDto {
    fn from(s: StatsSample) -> Self {
        Self {
            cpu: s.cpu_percent,
            memory: s.memory,
            memory_limit: s.memory_limit,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct DeployDto {
    commit: String,
    /// `sync`, `manual`, `retry` or `heal`.
    trigger: String,
    started_at: String,
    finished_at: String,
    /// `succeeded`, `failed` or `skipped`.
    outcome: String,
    /// What Compose printed, with secrets removed.
    output: String,
}

impl From<DeployRecord> for DeployDto {
    fn from(record: DeployRecord) -> Self {
        Self {
            commit: record.commit,
            trigger: record.trigger.as_str().into(),
            started_at: timestamp(record.started_at),
            finished_at: timestamp(record.finished_at),
            outcome: record.outcome.as_str().into(),
            output: record.output,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct DiffLineDto {
    /// `same`, `added` or `removed`.
    change: String,
    text: String,
}

#[derive(Serialize, ToSchema)]
pub struct DiffDto {
    /// The commit last deployed; absent if the service was never deployed.
    deployed_commit: Option<String>,
    has_changes: bool,
    lines: Vec<DiffLineDto>,
}

impl From<ComposeDiff> for DiffDto {
    fn from(diff: ComposeDiff) -> Self {
        Self {
            deployed_commit: diff.deployed_commit,
            has_changes: diff.has_changes,
            lines: diff
                .lines
                .into_iter()
                .map(|l| DiffLineDto {
                    change: l.change.as_str().into(),
                    text: l.text,
                })
                .collect(),
        }
    }
}
