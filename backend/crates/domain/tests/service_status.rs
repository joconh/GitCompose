//! Ported from tests/unit/test_engine_deploy.py
use chrono::{DateTime, Duration, Utc};
use git_compose_domain::container::{ContainerSnapshot, display_status, display_uptime};
use git_compose_domain::service::{ServiceState, aggregate};
use git_compose_domain::uptime::uptime;

fn now() -> DateTime<Utc> {
    "2026-03-10T12:00:00Z".parse().unwrap()
}

fn started(ago: Duration) -> String {
    (now() - ago).to_rfc3339()
}

fn snapshot(state: &str, health: Option<&str>) -> ContainerSnapshot {
    ContainerSnapshot {
        state: state.into(),
        health: health.map(Into::into),
        started_at: None,
    }
}

#[test]
fn uptime_uses_the_two_largest_units() {
    for (ago, expected) in [
        (Duration::seconds(30), "30s"),
        (Duration::seconds(310), "5m"),
        (Duration::minutes(135), "2h 15m"),
        (Duration::hours(76), "3d 4h"),
    ] {
        assert_eq!(uptime(&started(ago), now()), expected);
    }
}

#[test]
fn uptime_accepts_docker_nanoseconds() {
    assert_eq!(uptime("2026-03-10T11:59:00.252320781Z", now()), "59s");
}

#[test]
fn uptime_is_empty_for_unreadable_dates() {
    assert_eq!(uptime("invalid-date", now()), "");
    assert_eq!(uptime("", now()), "");
}

#[test]
fn status_priority() {
    let cases = [
        (vec![], ServiceState::Stopped),
        (vec![snapshot("exited", None)], ServiceState::Stopped),
        (vec![snapshot("running", None)], ServiceState::Running),
        (
            vec![snapshot("running", None), snapshot("exited", None)],
            ServiceState::Partial,
        ),
        (
            vec![snapshot("restarting", None), snapshot("running", None)],
            ServiceState::Restarting,
        ),
        (
            vec![
                snapshot("restarting", None),
                snapshot("running", Some("unhealthy")),
            ],
            ServiceState::Unhealthy,
        ),
    ];
    for (containers, expected) in cases {
        assert_eq!(aggregate(&containers).state, expected, "{containers:?}");
    }
}

#[test]
fn reports_the_latest_start() {
    let mut older = snapshot("running", None);
    older.started_at = Some("2026-03-01T00:00:00Z".into());
    let mut newer = snapshot("running", None);
    newer.started_at = Some("2026-03-02T00:00:00.123456789Z".into());
    let summary = aggregate(&[older, newer]);
    assert_eq!(
        summary.last_started.unwrap().to_rfc3339(),
        "2026-03-02T00:00:00.123456789+00:00"
    );
}

#[test]
fn a_never_started_container_has_no_start_time() {
    let mut never = snapshot("created", None);
    never.started_at = Some("0001-01-01T00:00:00Z".into());
    assert_eq!(aggregate(&[never]).last_started, None);
}

#[test]
fn state_names_match_the_labels_the_dashboard_knows() {
    assert_eq!(ServiceState::Unhealthy.as_str(), "unhealthy");
    assert_eq!(ServiceState::Stopped.as_str(), "stopped");
}

#[test]
fn health_takes_precedence_over_state_for_display() {
    assert_eq!(
        display_status(&snapshot("running", Some("healthy"))),
        "healthy"
    );
    assert_eq!(display_status(&snapshot("exited", None)), "exited");
}

#[test]
fn uptime_column_shows_the_state_when_not_running() {
    let mut running = snapshot("running", None);
    running.started_at = Some(started(Duration::seconds(5)));
    assert_eq!(display_uptime(&running, now()), "5s");
    assert_eq!(display_uptime(&snapshot("exited", None), now()), "exited");
}

#[test]
fn reports_names_shared_by_several_directories() {
    use git_compose_domain::service::duplicate_names;
    let services = [("web", "b/web"), ("db", "db"), ("web", "a/web")];
    assert_eq!(
        duplicate_names(&services),
        vec![("web", vec!["a/web", "b/web"])]
    );
    assert!(duplicate_names(&[("web", "web"), ("db", "db")]).is_empty());
}
