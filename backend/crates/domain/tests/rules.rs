use chrono::{DateTime, Utc};
use git_compose_domain::backup::BackupName;
use git_compose_domain::changes::affected_services;
use git_compose_domain::files::is_viewable;
use git_compose_domain::stats::{CpuSample, cpu_percent};
use git_compose_domain::system::PruneReport;

#[test]
fn backup_names_keep_the_existing_format() {
    let at: DateTime<Utc> = "2026-03-10T09:08:07Z".parse().unwrap();
    let name = BackupName::new("postgres", at);
    assert_eq!(name.as_str(), "postgres_bkp_20260310090807");
    assert_eq!(name.date(), "2026-03-10 09:08:07");
    assert_eq!(BackupName::parse(name.as_str()), Some(name));
}

#[test]
fn rejects_names_that_could_escape_the_data_directory() {
    for bad in [
        "../x_bkp_20260310090807",
        "a/b_bkp_20260310090807",
        "x_bkp_2026",
        "x_bkp_2026031009080a",
        "_bkp_20260310090807",
        "..",
        "postgres",
    ] {
        assert_eq!(BackupName::parse(bad), None, "{bad}");
    }
}

#[test]
fn a_backup_belongs_to_one_data_directory() {
    let name = BackupName::parse("postgres_bkp_20260310090807").unwrap();
    assert!(name.belongs_to("postgres"));
    assert!(!name.belongs_to("post"));
}

#[test]
fn maps_changed_files_to_services_on_directory_boundaries() {
    let services = [("app", "app"), ("app-2", "app-2"), ("db", "stacks/db")];
    let changed = [
        "app-2/docker-compose.yml",
        "stacks/db/conf/pg.conf",
        "README.md",
        "stacks/db/x",
    ];
    assert_eq!(affected_services(&changed, &services), vec!["app-2", "db"]);
    assert!(affected_services(&["README.md"], &services).is_empty());
}

#[test]
fn a_service_at_the_repository_root_owns_every_file() {
    assert_eq!(
        affected_services(&["any/file"], &[("data", "")]),
        vec!["data"]
    );
}

#[test]
fn only_configuration_files_are_viewable() {
    for name in [
        "docker-compose.yml",
        "A.YAML",
        ".env",
        "x.conf",
        "Dockerfile",
        "init.sql",
    ] {
        assert!(is_viewable(name), "{name}");
    }
    for name in ["id_rsa", "image.png", "binary"] {
        assert!(!is_viewable(name), "{name}");
    }
}

#[test]
fn cpu_percent_scales_by_core_count() {
    let previous = CpuSample {
        total: 100,
        system: 1000,
    };
    let current = CpuSample {
        total: 200,
        system: 2000,
    };
    assert_eq!(cpu_percent(previous, current, 4), 40.0);
    assert_eq!(cpu_percent(previous, current, 0), 10.0);
    assert_eq!(cpu_percent(current, current, 4), 0.0);
    assert_eq!(cpu_percent(current, previous, 4), 0.0);
}

#[test]
fn cpu_percent_is_rounded_to_two_decimals() {
    let previous = CpuSample {
        total: 0,
        system: 0,
    };
    assert_eq!(
        cpu_percent(
            previous,
            CpuSample {
                total: 1,
                system: 3
            },
            1
        ),
        33.33
    );
}

#[test]
fn prune_report_totals_the_reclaimed_space() {
    let report = PruneReport {
        containers_reclaimed: 100,
        networks_reclaimed: 200,
        volumes_reclaimed: 300,
        images_reclaimed: 400,
        build_cache_reclaimed: 500,
        ..PruneReport::default()
    };
    assert_eq!(report.total_reclaimed(), 1500);
}

#[test]
fn knows_whether_a_path_is_inside_a_directory() {
    use git_compose_domain::files::is_within;
    for (path, dir, expected) in [
        ("/pg/data", "/pg/data", true),
        ("/pg/data/pgdata", "/pg/data", true),
        ("/pg/data//pgdata/", "/pg/data/", true),
        ("/pg/data-2", "/pg/data", false),
        ("/pg", "/pg/data", false),
        ("/pg/data/../other", "/pg/data", false),
        ("pg/data", "/pg/data", false),
        ("", "/pg/data", false),
    ] {
        assert_eq!(is_within(path, dir), expected, "{path:?} in {dir:?}");
    }
}
