use chrono::{DateTime, Utc};

/// Docker reports this for containers that never started.
const NEVER: &str = "0001-01-01";

pub fn parse_timestamp(value: &str) -> Option<DateTime<Utc>> {
    if value.starts_with(NEVER) {
        return None;
    }
    DateTime::parse_from_rfc3339(value)
        .ok()
        .map(|date| date.with_timezone(&Utc))
}

/// Time since `started_at`, in its two largest units. Empty if unreadable.
pub fn uptime(started_at: &str, now: DateTime<Utc>) -> String {
    let Some(start) = parse_timestamp(started_at) else {
        return String::new();
    };
    let seconds = (now - start).num_seconds();
    let (minutes, hours, days) = (seconds / 60, seconds / 3600, seconds / 86400);
    if seconds < 60 {
        format!("{seconds}s")
    } else if minutes < 60 {
        format!("{minutes}m")
    } else if hours < 24 {
        format!("{hours}h {}m", minutes % 60)
    } else {
        format!("{days}d {}h", hours % 24)
    }
}
