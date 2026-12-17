//! What a deploy leaves behind, and the rules around retrying and recording it.

use std::time::Duration;

use chrono::{DateTime, Utc};

/// What started a deploy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trigger {
    /// A change found while polling Git.
    Sync,
    /// Someone asked for it through the API.
    Manual,
    /// A scheduled attempt after a failure.
    Retry,
    /// The agent repaired a service that drifted from Git (self-heal).
    Heal,
    /// Someone deployed the files of an earlier commit.
    Rollback,
}

impl Trigger {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sync => "sync",
            Self::Manual => "manual",
            Self::Retry => "retry",
            Self::Heal => "heal",
            Self::Rollback => "rollback",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        [
            Self::Sync,
            Self::Manual,
            Self::Retry,
            Self::Heal,
            Self::Rollback,
        ]
        .into_iter()
        .find(|t| t.as_str() == value)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Succeeded,
    Failed,
    /// Not attempted, for example because the agent was shutting down.
    Skipped,
}

impl Outcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Skipped => "skipped",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        [Self::Succeeded, Self::Failed, Self::Skipped]
            .into_iter()
            .find(|o| o.as_str() == value)
    }
}

/// One attempt to deploy one service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeployRecord {
    pub service: String,
    pub commit: String,
    pub trigger: Trigger,
    pub started_at: DateTime<Utc>,
    pub finished_at: DateTime<Utc>,
    pub outcome: Outcome,
    /// Already scrubbed of secrets and shortened, see [`scrub`] and [`truncate_tail`].
    pub output: String,
}

/// Attempts in total, the first one included.
pub const MAX_ATTEMPTS: u32 = 6;

const FIRST_DELAY: Duration = Duration::from_secs(60);
const LONGEST_DELAY: Duration = Duration::from_secs(30 * 60);

/// How long to wait before trying again, given the failures so far in a row.
/// `None` once the attempts are used up, and when nothing has failed.
pub fn retry_delay(failures: u32) -> Option<Duration> {
    if failures == 0 || failures >= MAX_ATTEMPTS {
        return None;
    }
    let delay = FIRST_DELAY * 2u32.pow(failures - 1);
    Some(delay.min(LONGEST_DELAY))
}

/// When to try again, given the failures so far in a row and the time now.
pub fn next_attempt(failures: u32, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let delay = chrono::Duration::from_std(retry_delay(failures)?).ok()?;
    now.checked_add_signed(delay)
}

/// The most that is stored per deploy.
pub const MAX_OUTPUT: usize = 16 * 1024;

const MASK: &str = "***";

/// Hides every secret value. Do this before [`truncate_tail`]: cutting first
/// could leave a fragment of a secret that no longer matches.
pub fn scrub(output: &str, secrets: &[&str]) -> String {
    let mut secrets: Vec<&str> = secrets.iter().copied().filter(|s| !s.is_empty()).collect();
    // A secret that contains another must go first, or a piece of it stays.
    secrets.sort_by_key(|s| std::cmp::Reverse(s.len()));
    secrets.iter().fold(output.to_string(), |text, secret| {
        text.replace(secret, MASK)
    })
}

/// The last `max` bytes at most, cut on a character boundary and marked with
/// `…`. Failures are explained at the end of the output.
pub fn truncate_tail(output: &str, max: usize) -> String {
    if output.len() <= max {
        return output.to_string();
    }
    let mut start = output.len() - max;
    while !output.is_char_boundary(start) {
        start += 1;
    }
    format!("…{}", &output[start..])
}

/// True when a file other than the compose file changed in the service's
/// directory. `up -d` notices a changed definition but not changed content of
/// a file that is mounted, so the containers must be recreated.
///
/// Paths are relative to the repository root and use `/`. An empty directory
/// is the root itself.
pub fn needs_recreate(changed: &[&str], directory: &str, compose_file: &str) -> bool {
    changed.iter().any(|file| {
        let inside = if directory.is_empty() {
            Some(*file)
        } else {
            file.strip_prefix(directory)
                .and_then(|rest| rest.strip_prefix('/'))
        };
        inside.is_some_and(|relative| relative != compose_file)
    })
}
