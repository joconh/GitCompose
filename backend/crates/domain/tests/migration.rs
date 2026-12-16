//! Rules from src/core/migration.py and migration_worker.sh
use std::collections::HashMap;

use git_compose_domain::migration::{MigrationPolicy, needs_migration, unexpected_restore_errors};

#[test]
fn only_a_major_version_change_needs_migration() {
    for (current, new, expected) in [
        ("postgres:15.3", "postgres:16.1", true),
        ("postgres:16.1", "postgres:15.3", true), // downgrade
        ("postgres:17.7-alpine", "postgres:18.1-alpine", true),
        ("postgres:15", "postgres:16", true),
        ("postgres:15.3", "postgres:15.4", false),
        ("postgres:16", "postgres:16", false),
        ("postgres:latest", "postgres:16", false),
        ("postgres:15", "postgres:latest", false),
        ("postgres", "postgres:16", false),
        ("registry:5000/postgres", "registry:5000/postgres:16", false),
        (
            "registry:5000/postgres:15",
            "registry:5000/postgres:16",
            true,
        ),
        ("postgres:15@sha256:aaa", "postgres:16@sha256:bbb", true),
    ] {
        assert_eq!(
            needs_migration(current, new),
            expected,
            "{current} -> {new}"
        );
    }
}

fn labels(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

#[test]
fn reads_the_policy_from_labels_with_defaults() {
    let policy = MigrationPolicy::from_labels(&labels(&[
        ("gitops.migration.enabled", "true"),
        ("gitops.migration.driver", "postgres"),
    ]))
    .unwrap();
    assert_eq!(policy.driver, "postgres");
    assert_eq!(policy.strategy, "blue-green-dump");
    assert_eq!(policy.user, "postgres");
    assert_eq!(policy.volume_path, "/var/lib/postgresql/data");
}

#[test]
fn label_overrides_win() {
    let policy = MigrationPolicy::from_labels(&labels(&[
        ("gitops.migration.enabled", "TRUE"),
        ("gitops.migration.driver", "postgres"),
        ("gitops.migration.user", "app"),
        ("gitops.migration.volume_path", "/pg"),
    ]))
    .unwrap();
    assert_eq!(
        (policy.user.as_str(), policy.volume_path.as_str()),
        ("app", "/pg")
    );
}

#[test]
fn no_policy_without_enabled_and_driver() {
    assert!(
        MigrationPolicy::from_labels(&labels(&[("gitops.migration.driver", "postgres")])).is_none()
    );
    assert!(
        MigrationPolicy::from_labels(&labels(&[("gitops.migration.enabled", "true")])).is_none()
    );
}

#[test]
fn tolerates_only_the_objects_the_new_server_created_itself() {
    let stderr = "\
psql:<stdin>:14: ERROR:  role \"app\" already exists
psql:<stdin>:20: ERROR:  database \"appdb\" already exists
psql:<stdin>:31: NOTICE:  something
psql:<stdin>:40: ERROR:  role \"other\" already exists
ERROR:  relation \"users\" does not exist
psql: FATAL:  connection lost
";
    let errors = unexpected_restore_errors(stderr, "app", "appdb");
    assert_eq!(errors.len(), 3, "{errors:?}");
    assert!(errors[0].contains("other"));
    assert!(errors[1].contains("users"));
    assert!(errors[2].contains("FATAL"));
}

#[test]
fn a_downgrade_may_set_a_session_parameter_the_older_server_lacks() {
    // Found by migrating 17 -> 16: pg_dumpall 17 writes `SET transaction_timeout`.
    let stderr = "ERROR:  unrecognized configuration parameter \"transaction_timeout\"\n\
                  ERROR:  unrecognized configuration parameter \"something_else\"";
    let errors = unexpected_restore_errors(stderr, "app", "appdb");
    assert_eq!(errors.len(), 1);
    assert!(errors[0].contains("something_else"));
}
