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
