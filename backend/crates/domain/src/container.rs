use chrono::{DateTime, Utc};

use crate::uptime::uptime;

/// What the runtime says about a container at one moment.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContainerSnapshot {
    /// `running`, `exited`, `restarting`, ...
    pub state: String,
    /// `healthy`, `unhealthy`, `starting`; `None` without a health check.
    pub health: Option<String>,
    pub started_at: Option<String>,
    /// Of a container that has exited.
    pub exit_code: Option<i64>,
}

pub fn display_status(snapshot: &ContainerSnapshot) -> &str {
    snapshot.health.as_deref().unwrap_or(&snapshot.state)
}

pub fn display_uptime(snapshot: &ContainerSnapshot, now: DateTime<Utc>) -> String {
    if snapshot.state != "running" {
        return snapshot.state.clone();
    }
    snapshot
        .started_at
        .as_deref()
        .map(|started| uptime(started, now))
        .unwrap_or_default()
}
