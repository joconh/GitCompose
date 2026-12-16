use std::collections::HashMap;

const LABEL_ENABLED: &str = "gitops.migration.enabled";
const LABEL_DRIVER: &str = "gitops.migration.driver";
const LABEL_STRATEGY: &str = "gitops.migration.strategy";
const LABEL_USER: &str = "gitops.migration.user";
const LABEL_VOLUME_PATH: &str = "gitops.migration.volume_path";

/// Containers that must be stopped while the named container is migrated.
pub const LABEL_DEPENDS_ON: &str = "gitops.depends_on";
pub const DEFAULT_VOLUME_PATH: &str = "/var/lib/postgresql/data";

pub fn is_enabled(labels: &HashMap<String, String>) -> bool {
    labels
        .get(LABEL_ENABLED)
        .is_some_and(|value| value.eq_ignore_ascii_case("true"))
}

pub fn volume_path(labels: &HashMap<String, String>) -> &str {
    labels
        .get(LABEL_VOLUME_PATH)
        .map_or(DEFAULT_VOLUME_PATH, String::as_str)
}

/// How a container asks to be migrated. Values may still contain placeholders.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationPolicy {
    pub driver: String,
    pub strategy: String,
    pub user: String,
    pub volume_path: String,
}

impl MigrationPolicy {
    pub fn from_labels(labels: &HashMap<String, String>) -> Option<Self> {
        if !is_enabled(labels) {
            return None;
        }
        let or =
            |key: &str, default: &str| labels.get(key).map_or(default, String::as_str).to_string();
        Some(Self {
            driver: labels.get(LABEL_DRIVER)?.clone(),
            strategy: or(LABEL_STRATEGY, "blue-green-dump"),
            user: or(LABEL_USER, "postgres"),
            volume_path: volume_path(labels).to_string(),
        })
    }
}

fn major_version(image: &str) -> Option<u32> {
    let reference = image.split('@').next()?;
    // A colon before the last slash is a registry port, not a tag.
    let (_, tag) = reference.rsplit('/').next()?.split_once(':')?;
    if tag.contains("latest") {
        return None;
    }
    tag.split(['.', '-']).next()?.parse().ok()
}

/// True when both images carry a version and the major number differs,
/// upwards or downwards.
pub fn needs_migration(current: &str, new: &str) -> bool {
    match (major_version(current), major_version(new)) {
        (Some(current), Some(new)) => current != new,
        _ => false,
    }
}

/// Errors in `psql` output that mean data may be missing.
///
/// The new server creates its own superuser and database before the dump is
/// restored, so "already exists" for exactly those two is expected. When
/// downgrading, the newer dump also sets a session timeout unknown to the older
/// server, which has no effect on the data.
pub fn unexpected_restore_errors(stderr: &str, user: &str, database: &str) -> Vec<String> {
    let expected = [
        format!("role \"{user}\" already exists"),
        format!("database \"{database}\" already exists"),
        "unrecognized configuration parameter \"transaction_timeout\"".to_string(),
    ];
    stderr
        .lines()
        .filter(|line| {
            ["ERROR:", "FATAL:", "PANIC:"]
                .iter()
                .any(|level| line.contains(level))
        })
        .filter(|line| {
            !expected
                .iter()
                .any(|message| line.trim_end().ends_with(message))
        })
        .map(str::to_string)
        .collect()
}
