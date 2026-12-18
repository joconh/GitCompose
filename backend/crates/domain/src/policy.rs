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

/// A command to run in one service of the compose file before or after a deploy.
pub const LABEL_PRE_DEPLOY: &str = "gitcompose.pre_deploy";
pub const LABEL_POST_DEPLOY: &str = "gitcompose.post_deploy";
/// Services (directories) to deploy first, separated by commas.
pub const LABEL_AFTER: &str = "gitcompose.after";

/// One entry under `services:` of a compose file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComposeService {
    pub name: String,
    pub labels: HashMap<String, String>,
    /// The `network_mode` of the service, as written.
    pub network_mode: Option<String>,
}

/// A command run in a fresh container of the named compose service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hook {
    pub service: String,
    /// As written; split with `order::split_command` when it runs.
    pub command: String,
}

/// What the labels of a compose file ask of the agent.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ServiceOptions {
    pub sync: SyncPolicy,
    /// Redeploy by itself when the service drifts from Git. Off unless asked.
    pub self_heal: bool,
    /// Take the service down when its directory is deleted from Git. Never
    /// removes volumes. Off unless asked.
    pub prune: bool,
    /// Run before `compose up`; a failure stops the deploy.
    pub pre_deploy: Vec<Hook>,
    /// Run after `compose up`; a failure fails the deploy.
    pub post_deploy: Vec<Hook>,
    /// Services to deploy before this one in the same sync.
    pub after: Vec<String>,
    /// Services that use the network of another one (`network_mode:
    /// service:x`). Compose stores the id of that container in their hash, so
    /// the hash Git asks for can never match it.
    pub shares_network: Vec<String>,
}

impl ServiceOptions {
    pub fn from_services(services: &[ComposeService]) -> Self {
        let values = |key: &'static str| {
            services
                .iter()
                .filter_map(move |s| s.labels.get(key).map(|value| (s, value)))
        };
        let on =
            |key: &'static str| values(key).any(|(_, v)| v.trim().eq_ignore_ascii_case("true"));
        let hooks = |key: &'static str| {
            values(key)
                .filter(|(_, command)| !command.trim().is_empty())
                .map(|(service, command)| Hook {
                    service: service.name.clone(),
                    command: command.trim().to_string(),
                })
                .collect()
        };
        let mut after: Vec<String> = Vec::new();
        for name in values(LABEL_AFTER)
            .flat_map(|(_, v)| v.split(','))
            .map(str::trim)
            .filter(|n| !n.is_empty())
        {
            if !after.iter().any(|a| a == name) {
                after.push(name.to_string());
            }
        }
        Self {
            sync: SyncPolicy::from_values(values(LABEL_SYNC).map(|(_, v)| v.as_str())),
            self_heal: on(LABEL_SELF_HEAL),
            prune: on(LABEL_PRUNE),
            pre_deploy: hooks(LABEL_PRE_DEPLOY),
            post_deploy: hooks(LABEL_POST_DEPLOY),
            after,
            shares_network: services
                .iter()
                .filter(|s| {
                    s.network_mode
                        .as_deref()
                        .is_some_and(|m| m.trim().starts_with("service:"))
                })
                .map(|s| s.name.clone())
                .collect(),
        }
    }
}
