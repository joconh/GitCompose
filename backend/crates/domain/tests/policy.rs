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

    use git_compose_domain::policy::{ComposeService, ServiceOptions, SyncPolicy};

    fn labels(pairs: &[(&str, &str)]) -> ComposeService {
        ComposeService {
            name: "app".into(),
            labels: pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect::<HashMap<_, _>>(),
            network_mode: None,
        }
    }

    #[test]
    fn nothing_asked_means_the_defaults() {
        let options = ServiceOptions::from_services(&[labels(&[("traefik.enable", "true")])]);
        assert_eq!(options.sync, SyncPolicy::Automatic);
        assert!(!options.self_heal);
    }

    #[test]
    fn labels_of_any_service_of_the_file_count() {
        let options = ServiceOptions::from_services(&[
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
                ServiceOptions::from_services(&[labels(&[("gitcompose.self_heal", value)])]);
            assert_eq!(options.self_heal, expected, "{value:?}");
        }
    }
}

#[test]
fn prune_is_on_only_when_clearly_asked_for() {
    use std::collections::HashMap;

    use git_compose_domain::policy::{ComposeService, ServiceOptions};
    for (value, expected) in [
        ("true", true),
        ("TRUE", true),
        ("false", false),
        ("1", false),
    ] {
        let labels = HashMap::from([("gitcompose.prune".to_string(), value.to_string())]);
        let service = ComposeService {
            name: "app".into(),
            labels,
            network_mode: None,
        };
        assert_eq!(
            ServiceOptions::from_services(&[service]).prune,
            expected,
            "{value:?}"
        );
    }
}

mod hooks_and_order {
    use std::collections::HashMap;

    use git_compose_domain::policy::{ComposeService, Hook, ServiceOptions};

    fn service(name: &str, pairs: &[(&str, &str)]) -> ComposeService {
        ComposeService {
            name: name.into(),
            labels: pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect::<HashMap<_, _>>(),
            network_mode: None,
        }
    }

    #[test]
    fn hooks_run_in_the_service_that_carries_the_label() {
        let options = ServiceOptions::from_services(&[
            service("db", &[]),
            service(
                "app",
                &[
                    ("gitcompose.pre_deploy", "php artisan down"),
                    ("gitcompose.post_deploy", "php artisan up"),
                ],
            ),
        ]);
        assert_eq!(
            options.pre_deploy,
            [Hook {
                service: "app".into(),
                command: "php artisan down".into()
            }]
        );
        assert_eq!(options.post_deploy[0].command, "php artisan up");
    }

    #[test]
    fn a_blank_hook_is_no_hook() {
        let options =
            ServiceOptions::from_services(&[service("app", &[("gitcompose.pre_deploy", "  ")])]);
        assert!(options.pre_deploy.is_empty());
    }

    #[test]
    fn after_lists_the_services_to_deploy_first() {
        let options = ServiceOptions::from_services(&[
            service("web", &[("gitcompose.after", "db, cache")]),
            service("worker", &[("gitcompose.after", "db")]),
        ]);
        assert_eq!(options.after, ["db", "cache"]);
    }
}

mod shared_network {
    use std::collections::HashMap;

    use git_compose_domain::policy::{ComposeService, ServiceOptions};

    fn service(name: &str, network_mode: Option<&str>) -> ComposeService {
        ComposeService {
            name: name.into(),
            labels: HashMap::new(),
            network_mode: network_mode.map(str::to_string),
        }
    }

    #[test]
    fn a_service_that_uses_the_network_of_another_is_listed() {
        let options = ServiceOptions::from_services(&[
            service("vpn", None),
            service("kuma", Some("service:vpn")),
            service("host", Some("host")),
            service("other", Some("container:fixed-name")),
        ]);
        assert_eq!(options.shares_network, ["kuma"]);
    }
}
