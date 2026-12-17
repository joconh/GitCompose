//! How a service asks to be kept in step with Git.

use std::collections::HashMap;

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

/// The label that turns self-heal on.
pub const LABEL_SELF_HEAL: &str = "gitcompose.self_heal";
/// The label that turns prune on.
pub const LABEL_PRUNE: &str = "gitcompose.prune";

/// What the labels of a compose file ask of the agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ServiceOptions {
    pub sync: SyncPolicy,
    /// Redeploy by itself when the service drifts from Git. Off unless asked.
    pub self_heal: bool,
    /// Take the service down when its directory is deleted from Git. Never
    /// removes volumes. Off unless asked.
    pub prune: bool,
}

impl ServiceOptions {
    /// `services` holds the labels of each service of the compose file.
    pub fn from_labels<'a>(services: &'a [HashMap<String, String>]) -> Self {
        let values = |key: &'a str| services.iter().filter_map(move |s| s.get(key));
        let on = |key: &'a str| values(key).any(|v| v.trim().eq_ignore_ascii_case("true"));
        Self {
            sync: SyncPolicy::from_values(values(LABEL_SYNC).map(String::as_str)),
            self_heal: on(LABEL_SELF_HEAL),
            prune: on(LABEL_PRUNE),
        }
    }
}
