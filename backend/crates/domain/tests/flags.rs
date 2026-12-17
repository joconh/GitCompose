use std::collections::BTreeMap;

use git_compose_domain::flags::{checkable_image, config_changed, image_is_newer, secrets_changed};
use git_compose_domain::service::Observed;

fn wanted() -> BTreeMap<String, String> {
    [("app", "h1")]
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .into()
}

fn running<'a>(service: &'a str, hash: Option<&'a str>) -> Observed<'a> {
    Observed {
        service,
        state: "running",
        hash,
    }
}

#[test]
fn the_configuration_changed_when_a_running_container_has_another_hash() {
    assert!(config_changed(&wanted(), &[running("app", Some("old"))]));
    assert!(!config_changed(&wanted(), &[running("app", Some("h1"))]));
}

#[test]
fn a_missing_or_stopped_container_is_not_a_changed_configuration() {
    assert!(!config_changed(&wanted(), &[]));
    let stopped = Observed {
        service: "app",
        state: "exited",
        hash: Some("old"),
    };
    assert!(!config_changed(&wanted(), &[stopped]));
}

#[test]
fn a_container_without_a_hash_or_of_no_wanted_service_is_ignored() {
    assert!(!config_changed(&wanted(), &[running("app", None)]));
    assert!(!config_changed(&wanted(), &[running("one-off", Some("x"))]));
}

#[test]
fn secrets_changed_only_when_nothing_in_git_explains_the_new_hash() {
    assert!(secrets_changed(true, true, false));
    // The compose file changed since the last deploy: Git explains it.
    assert!(!secrets_changed(true, false, false));
    // A file of the service changed (.env, a mounted file).
    assert!(!secrets_changed(true, true, true));
    assert!(!secrets_changed(false, true, false));
}

#[test]
fn an_image_is_newer_when_the_registry_digest_is_not_one_we_hold() {
    let local = vec!["sha256:aaa".to_string(), "sha256:bbb".to_string()];
    assert!(image_is_newer(&local, "sha256:ccc"));
    assert!(!image_is_newer(&local, "sha256:bbb"));
}

#[test]
fn an_image_that_was_never_pulled_is_not_called_outdated() {
    assert!(!image_is_newer(&[], "sha256:ccc"));
}

#[test]
fn images_pinned_by_digest_or_built_from_variables_are_not_checked() {
    assert!(checkable_image("nginx:1.27"));
    assert!(checkable_image("ghcr.io/joconh/gitcompose"));
    assert!(!checkable_image("nginx@sha256:abc"));
    assert!(!checkable_image("nginx:1.27@sha256:abc"));
    assert!(!checkable_image("${REGISTRY}/app:1"));
    assert!(!checkable_image(""));
}
