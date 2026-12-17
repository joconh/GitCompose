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
        ("gitcompose.migration.enabled", "true"),
        ("gitcompose.migration.driver", "postgres"),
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
        ("gitcompose.migration.enabled", "TRUE"),
        ("gitcompose.migration.driver", "postgres"),
        ("gitcompose.migration.user", "app"),
        ("gitcompose.migration.volume_path", "/pg"),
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
        MigrationPolicy::from_labels(&labels(&[("gitcompose.migration.driver", "postgres")]))
            .is_none()
    );
    assert!(
        MigrationPolicy::from_labels(&labels(&[("gitcompose.migration.enabled", "true")]))
            .is_none()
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

mod recovery {
    use git_compose_domain::migration::{Recovery, has_room_for_copy, recovery_for, temp_name};

    #[test]
    fn a_missing_data_directory_with_finished_new_data_completes_the_swap() {
        let entries = ["data_bkp_20260310090807", "data_migration_temp", "other"];
        assert_eq!(recovery_for("data", &entries), Recovery::CompleteSwap);
    }

    #[test]
    fn a_missing_data_directory_without_new_data_restores_the_newest_backup() {
        let entries = ["data_bkp_20260101000000", "data_bkp_20260310090807"];
        assert_eq!(
            recovery_for("data", &entries),
            Recovery::RestoreBackup("data_bkp_20260310090807".into())
        );
    }

    #[test]
    fn backups_of_other_directories_are_not_restored() {
        assert_eq!(
            recovery_for("data", &["db_bkp_20260310090807"]),
            Recovery::Nothing
        );
        assert_eq!(recovery_for("data", &[]), Recovery::Nothing);
    }

    #[test]
    fn an_intact_data_directory_only_loses_the_unfinished_copy() {
        assert_eq!(
            recovery_for("data", &["data", &temp_name("data")]),
            Recovery::DiscardTemp
        );
        assert_eq!(
            recovery_for("data", &["data", "data_bkp_20260310090807"]),
            Recovery::Nothing
        );
    }

    #[test]
    fn a_copy_needs_the_data_size_plus_a_fifth() {
        assert!(has_room_for_copy(1000, 1200));
        assert!(!has_room_for_copy(1000, 1199));
        assert!(has_room_for_copy(0, 0));
    }
}
