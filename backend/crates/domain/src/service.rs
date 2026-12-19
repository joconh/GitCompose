use chrono::{DateTime, Utc};

use crate::container::ContainerSnapshot;
use crate::uptime::parse_timestamp;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceState {
    Running,
    Partial,
    Restarting,
    Unhealthy,
    Stopped,
    Unknown,
}

impl ServiceState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Partial => "partial",
            Self::Restarting => "restarting",
            Self::Unhealthy => "unhealthy",
            Self::Stopped => "stopped",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServiceSummary {
    pub state: ServiceState,
    pub last_started: Option<DateTime<Utc>>,
}

/// Combines container states: unhealthy > restarting > partial > running > stopped.
pub fn aggregate(containers: &[ContainerSnapshot]) -> ServiceSummary {
    let running = containers.iter().filter(|c| c.state == "running").count();
    let unhealthy = containers
        .iter()
        .any(|c| c.health.as_deref() == Some("unhealthy"));

    let state = if unhealthy {
        ServiceState::Unhealthy
    } else if containers.iter().any(|c| c.state == "restarting") {
        ServiceState::Restarting
    } else if running == 0 {
        ServiceState::Stopped
    } else if running < containers.len() {
        ServiceState::Partial
    } else {
        ServiceState::Running
    };

    let last_started = containers
        .iter()
        .filter_map(|c| c.started_at.as_deref().and_then(parse_timestamp))
        .max();

    ServiceSummary {
        state,
        last_started,
    }
}

/// Names used by more than one directory, with those directories, both in
/// sorted order. Compose projects are named after the directory, so such
/// services would share containers.
pub fn duplicate_names<'a>(services: &[(&'a str, &'a str)]) -> Vec<(&'a str, Vec<&'a str>)> {
    let mut by_name: std::collections::BTreeMap<&str, Vec<&str>> = Default::default();
    for (name, directory) in services {
        by_name.entry(name).or_default().push(directory);
    }
    by_name
        .into_iter()
        .filter(|(_, directories)| directories.len() > 1)
        .map(|(name, mut directories)| {
            directories.sort_unstable();
            (name, directories)
        })
        .collect()
}

/// Where a service stands against what Git asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncState {
    Synced,
    OutOfSync,
    Failed,
    Progressing,
    /// Could not be worked out, for example while the vault is unreachable.
    Unknown,
}

impl SyncState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Synced => "synced",
            Self::OutOfSync => "out_of_sync",
            Self::Failed => "failed",
            Self::Progressing => "progressing",
            Self::Unknown => "unknown",
        }
    }
}

/// A container of the service, as Docker reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Observed<'a> {
    /// Compose service name (`com.docker.compose.service`).
    pub service: &'a str,
    pub state: &'a str,
    /// `com.docker.compose.config-hash`.
    pub hash: Option<&'a str>,
}

pub struct SyncEvidence<'a> {
    /// The last deploy failed, or one is waiting to be retried.
    pub failing: bool,
    /// A deploy is running now.
    pub deploying: bool,
    /// Hash per Compose service that Git asks for.
    pub wanted: &'a std::collections::BTreeMap<String, String>,
    pub containers: &'a [Observed<'a>],
    /// A file of the service changed after the last deploy. The hash cannot see
    /// the content of a mounted file.
    pub files_changed: bool,
}

/// The state `Observed` carries for a container that finished cleanly.
pub const COMPLETED: &str = "completed";

/// A container that ran to the end and exited cleanly: a migration, a seed, a
/// job. Compose leaves it there on purpose.
pub fn is_completed(state: &str, exit_code: Option<i64>) -> bool {
    state == "exited" && exit_code == Some(0)
}

/// Failed, then Progressing, then OutOfSync outrank Synced. A container that
/// belongs to no wanted service is ignored: one-off runs leave such containers.
pub fn sync_state(evidence: &SyncEvidence) -> SyncState {
    if evidence.failing {
        return SyncState::Failed;
    }
    let moving = |c: &Observed| matches!(c.state, "restarting" | "created");
    if evidence.deploying || evidence.containers.iter().any(moving) {
        return SyncState::Progressing;
    }
    let drifted = evidence.wanted.iter().any(|(service, hash)| {
        let mine: Vec<_> = evidence
            .containers
            .iter()
            .filter(|c| c.service == service)
            .collect();
        mine.is_empty()
            || mine.iter().any(|c| {
                !(c.state == "running" || c.state == COMPLETED) || c.hash != Some(hash.as_str())
            })
    });
    if drifted || evidence.files_changed {
        SyncState::OutOfSync
    } else {
        SyncState::Synced
    }
}
