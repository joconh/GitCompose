//! Things worth a second look that are not, by themselves, out of sync.

use std::collections::BTreeMap;

use crate::service::Observed;

/// A running container of a wanted service has another configuration hash than
/// Git asks for. Containers that are missing or stopped say nothing about it.
pub fn config_changed(wanted: &BTreeMap<String, String>, containers: &[Observed]) -> bool {
    containers.iter().any(|c| {
        c.state == "running"
            && wanted
                .get(c.service)
                .is_some_and(|hash| c.hash.is_some_and(|actual| actual != hash))
    })
}

/// The configuration changed although nothing in Git did: the compose file is
/// the one last deployed and no file of the service changed since. What is left
/// is a value that comes from outside, most likely a secret in the vault.
pub fn secrets_changed(config_changed: bool, compose_unchanged: bool, files_changed: bool) -> bool {
    config_changed && compose_unchanged && !files_changed
}

/// The registry holds an image we do not have. An image never pulled has
/// nothing to compare with.
pub fn image_is_newer(local_digests: &[String], remote_digest: &str) -> bool {
    !local_digests.is_empty() && !local_digests.iter().any(|d| d == remote_digest)
}

/// Whether the registry can say if there is a newer image: not for one pinned by
/// digest, and not for a name that is only known after Compose fills it in.
pub fn checkable_image(reference: &str) -> bool {
    !reference.trim().is_empty() && !reference.contains('@') && !reference.contains('$')
}
