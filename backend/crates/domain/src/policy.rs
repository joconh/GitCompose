//! How a service asks to be kept in step with Git.

/// The label that sets the policy, on any service of the compose file.
pub const LABEL_SYNC: &str = "gitcompose.sync";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SyncPolicy {
    /// Redeployed when Git changes it.
    #[default]
    Automatic,
    /// Only deployed on request; a change in Git shows as out of sync.
    Manual,
}

impl SyncPolicy {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Automatic => "automatic",
            Self::Manual => "manual",
        }
    }

    /// The policy of one compose project, from the `gitcompose.sync` values of its
    /// services. The project is deployed as a whole, so one `manual` makes it
    /// manual. A value that is not understood also counts as manual: a typo
    /// must not start deploying a service its author meant to hold back.
    pub fn from_values<'a>(values: impl IntoIterator<Item = &'a str>) -> Self {
        let manual = values
            .into_iter()
            .any(|v| !v.trim().eq_ignore_ascii_case("automatic"));
        if manual {
            Self::Manual
        } else {
            Self::Automatic
        }
    }
}
