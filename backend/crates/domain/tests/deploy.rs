use std::time::Duration;

use git_compose_domain::deploy::{
    MAX_ATTEMPTS, Outcome, Trigger, needs_recreate, next_attempt, retry_delay, scrub, truncate_tail,
};

#[test]
fn triggers_and_outcomes_round_trip_through_their_stored_names() {
    for trigger in [Trigger::Sync, Trigger::Manual, Trigger::Retry] {
        assert_eq!(Trigger::parse(trigger.as_str()), Some(trigger));
    }
    for outcome in [Outcome::Succeeded, Outcome::Failed, Outcome::Skipped] {
        assert_eq!(Outcome::parse(outcome.as_str()), Some(outcome));
    }
    assert_eq!(Trigger::parse("cron"), None);
    assert_eq!(Outcome::parse(""), None);
}

#[test]
fn retries_back_off_exponentially_up_to_a_cap() {
    assert_eq!(retry_delay(1), Some(Duration::from_secs(60)));
    assert_eq!(retry_delay(2), Some(Duration::from_secs(120)));
    assert_eq!(retry_delay(3), Some(Duration::from_secs(240)));
    assert_eq!(retry_delay(5), Some(Duration::from_secs(960)));
}

#[test]
fn the_delay_never_exceeds_thirty_minutes() {
    for failures in 1..MAX_ATTEMPTS {
        assert!(retry_delay(failures).unwrap() <= Duration::from_secs(30 * 60));
    }
}

#[test]
fn gives_up_after_the_last_attempt_and_does_not_retry_without_a_failure() {
    assert!(retry_delay(MAX_ATTEMPTS - 1).is_some());
    assert_eq!(retry_delay(MAX_ATTEMPTS), None);
    assert_eq!(retry_delay(u32::MAX), None);
    assert_eq!(retry_delay(0), None);
}

#[test]
fn scrub_replaces_every_occurrence_of_each_secret() {
    let out = scrub(
        "login hunter2 ok; again hunter2; token abc123",
        &["hunter2", "abc123"],
    );
    assert_eq!(out, "login *** ok; again ***; token ***");
}

#[test]
fn scrub_removes_the_longer_secret_whole_when_one_contains_another() {
    // Replacing "pass" first would leave "***word1" and reveal a suffix.
    let out = scrub("value=password1", &["pass", "password1"]);
    assert_eq!(out, "value=***");
}

#[test]
fn scrub_ignores_empty_secrets() {
    assert_eq!(scrub("nothing to hide", &["", ""]), "nothing to hide");
}

#[test]
fn truncate_keeps_the_end_where_errors_are() {
    let text = "a".repeat(10) + "END";
    let cut = truncate_tail(&text, 5);
    assert!(cut.ends_with("END"), "{cut}");
    assert!(cut.starts_with('…'), "{cut}");
    assert_eq!(truncate_tail("short", 5), "short");
}

#[test]
fn truncate_does_not_split_a_character() {
    // 'é' takes two bytes; a cut in its middle must move forward.
    let cut = truncate_tail("ééééé", 5);
    assert!(cut.ends_with("éé"), "{cut}");
    assert!(cut.len() <= 5 + '…'.len_utf8());
}

#[test]
fn a_changed_mounted_file_forces_a_recreate() {
    assert!(needs_recreate(
        &["app/nginx.conf"],
        "app",
        "docker-compose.yml"
    ));
    assert!(needs_recreate(
        &["app/conf/site.conf", "other/x"],
        "app",
        "docker-compose.yml"
    ));
}

#[test]
fn a_changed_compose_file_alone_does_not() {
    // `up -d` already notices a changed definition.
    assert!(!needs_recreate(
        &["app/docker-compose.yml"],
        "app",
        "docker-compose.yml"
    ));
}

#[test]
fn files_of_other_services_do_not_count() {
    assert!(!needs_recreate(
        &["application/x.conf", "other/x"],
        "app",
        "docker-compose.yml"
    ));
}

#[test]
fn a_service_in_the_repository_root_owns_every_other_file() {
    assert!(needs_recreate(&["x.conf"], "", "docker-compose.yml"));
    assert!(!needs_recreate(
        &["docker-compose.yml"],
        "",
        "docker-compose.yml"
    ));
}

#[test]
fn the_next_attempt_is_the_delay_after_now() {
    let now: chrono::DateTime<chrono::Utc> = "2026-03-10T09:08:07Z".parse().unwrap();
    assert_eq!(
        next_attempt(1, now),
        Some(now + chrono::Duration::seconds(60))
    );
    assert_eq!(
        next_attempt(3, now),
        Some(now + chrono::Duration::seconds(240))
    );
    assert_eq!(next_attempt(MAX_ATTEMPTS, now), None);
}
