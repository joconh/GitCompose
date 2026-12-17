use git_compose_domain::policy::SyncPolicy;

#[test]
fn no_label_means_automatic() {
    assert_eq!(SyncPolicy::from_values([]), SyncPolicy::Automatic);
}

#[test]
fn manual_in_any_service_holds_the_whole_project() {
    assert_eq!(SyncPolicy::from_values(["manual"]), SyncPolicy::Manual);
    assert_eq!(
        SyncPolicy::from_values(["automatic", "Manual"]),
        SyncPolicy::Manual
    );
}

#[test]
fn automatic_is_spelled_out_or_left_out() {
    assert_eq!(
        SyncPolicy::from_values(["automatic", " AUTOMATIC "]),
        SyncPolicy::Automatic
    );
}

#[test]
fn a_value_not_understood_holds_the_service_back() {
    assert_eq!(SyncPolicy::from_values(["manul"]), SyncPolicy::Manual);
    assert_eq!(SyncPolicy::from_values([""]), SyncPolicy::Manual);
}

mod options {
    use std::collections::HashMap;

    use git_compose_domain::policy::{ServiceOptions, SyncPolicy};

    fn labels(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn nothing_asked_means_the_defaults() {
        let options = ServiceOptions::from_labels(&[labels(&[("traefik.enable", "true")])]);
        assert_eq!(options.sync, SyncPolicy::Automatic);
        assert!(!options.self_heal);
    }

    #[test]
    fn labels_of_any_service_of_the_file_count() {
        let options = ServiceOptions::from_labels(&[
            labels(&[]),
            labels(&[
                ("gitcompose.sync", "manual"),
                ("gitcompose.self_heal", "true"),
            ]),
        ]);
        assert_eq!(options.sync, SyncPolicy::Manual);
        assert!(options.self_heal);
    }

    #[test]
    fn self_heal_is_on_only_when_clearly_asked_for() {
        for (value, expected) in [
            ("true", true),
            (" TRUE ", true),
            ("false", false),
            ("yes", false),
            ("", false),
        ] {
            let options =
                ServiceOptions::from_labels(&[labels(&[("gitcompose.self_heal", value)])]);
            assert_eq!(options.self_heal, expected, "{value:?}");
        }
    }
}

#[test]
fn prune_is_on_only_when_clearly_asked_for() {
    use std::collections::HashMap;

    use git_compose_domain::policy::ServiceOptions;
    for (value, expected) in [
        ("true", true),
        ("TRUE", true),
        ("false", false),
        ("1", false),
    ] {
        let labels = HashMap::from([("gitcompose.prune".to_string(), value.to_string())]);
        assert_eq!(
            ServiceOptions::from_labels(&[labels]).prune,
            expected,
            "{value:?}"
        );
    }
}
