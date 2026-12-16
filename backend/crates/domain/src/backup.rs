use chrono::{DateTime, Utc};

const MARKER: &str = "_bkp_";
const TIMESTAMP_DIGITS: usize = 14;

/// `<data dir>_bkp_YYYYMMDDHHMMSS`. A value of this type is always a plain
/// directory name, so it is safe to join onto a path.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct BackupName(String);

impl BackupName {
    pub fn new(data_dir: &str, at: DateTime<Utc>) -> Self {
        Self(format!("{data_dir}{MARKER}{}", at.format("%Y%m%d%H%M%S")))
    }

    pub fn parse(name: &str) -> Option<Self> {
        let (data_dir, timestamp) = name.rsplit_once(MARKER)?;
        let plain = !data_dir.is_empty()
            && !data_dir.starts_with('.')
            && data_dir
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'));
        let stamped =
            timestamp.len() == TIMESTAMP_DIGITS && timestamp.bytes().all(|b| b.is_ascii_digit());
        (plain && stamped).then(|| Self(name.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn belongs_to(&self, data_dir: &str) -> bool {
        self.0
            .rsplit_once(MARKER)
            .is_some_and(|(owner, _)| owner == data_dir)
    }

    /// `YYYY-MM-DD HH:MM:SS`
    pub fn date(&self) -> String {
        let t = &self.0[self.0.len() - TIMESTAMP_DIGITS..];
        format!(
            "{}-{}-{} {}:{}:{}",
            &t[0..4],
            &t[4..6],
            &t[6..8],
            &t[8..10],
            &t[10..12],
            &t[12..14]
        )
    }
}
