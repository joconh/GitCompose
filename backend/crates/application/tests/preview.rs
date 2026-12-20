mod support;

use git_compose_application::Outcome;
use git_compose_application::ports::{ChangeKind, Commit, Incoming, Pause};
use git_compose_domain::policy::SyncPolicy;
use support::*;

fn incoming(changes: &[(&str, ChangeKind)]) -> Incoming {
    Incoming {
        commit: Commit {
            hash: "def456".into(),
            message: "bump".into(),
        },
        changes: changes.iter().map(|(p, k)| (p.to_string(), *k)).collect(),
        rewritten: false,
    }
}

fn outcome(plan: &git_compose_application::Plan, name: &str) -> Outcome {
    plan.services
        .iter()
        .find(|s| s.name == name)
        .unwrap_or_else(|| panic!("{name} is not in the plan"))
        .outcome
        .clone()
}

#[tokio::test]
async fn nothing_new_means_no_plan_and_nothing_is_touched() {
    let world = World::default();
    world.add_service("web", "a");
    assert!(world.synchronizer().preview().await.unwrap().is_none());
    assert!(!world.happened("up "));
    assert!(!world.happened("git update"));
}

#[tokio::test]
async fn lists_what_a_sync_would_deploy_without_deploying_or_notifying() {
    let world = World::default();
    world.add_service("web", "a");
    world.add_service("other", "b");
    world.with(|s| {
        s.incoming = Some(incoming(&[
            ("web/docker-compose.yml", ChangeKind::Modified),
            ("web/nginx.conf", ChangeKind::Modified),
        ]))
    });
    let plan = world.synchronizer().preview().await.unwrap().unwrap();
    assert_eq!(plan.from.hash, "abc123");
    assert_eq!(plan.to.hash, "def456");
    assert_eq!(plan.services.len(), 1);
    assert_eq!(outcome(&plan, "web"), Outcome::Deploy { recreate: true });
    assert_eq!(
        plan.services[0].files,
        ["web/docker-compose.yml", "web/nginx.conf"]
    );
    assert!(!world.happened("up "));
    assert!(!world.happened("git update"));
    assert!(!world.happened("notify"));
    assert!(world.with(|s| s.records.is_empty()));
}

#[tokio::test]
async fn a_changed_compose_file_alone_does_not_recreate() {
    let world = World::default();
    world.add_service("web", "a");
    world.with(|s| {
        s.incoming = Some(incoming(&[(
            "web/docker-compose.yml",
            ChangeKind::Modified,
        )]))
    });
    let plan = world.synchronizer().preview().await.unwrap().unwrap();
    assert_eq!(outcome(&plan, "web"), Outcome::Deploy { recreate: false });
}

#[tokio::test]
async fn says_why_a_service_is_held_back() {
    let world = World::default();
    world.add_service("manual", "a");
    world.add_service("paused", "b");
    world.with(|s| {
        s.options.entry("manual".into()).or_default().sync = SyncPolicy::Manual;
        s.pauses.insert(
            "paused".into(),
            Pause {
                service: "paused".into(),
                commit: "old".into(),
                since: chrono::DateTime::from_timestamp(0, 0).unwrap(),
            },
        );
        s.incoming = Some(incoming(&[
            ("manual/f", ChangeKind::Modified),
            ("paused/f", ChangeKind::Modified),
        ]));
    });
    let plan = world.synchronizer().preview().await.unwrap().unwrap();
    assert_eq!(outcome(&plan, "manual"), Outcome::HeldManual);
    assert_eq!(outcome(&plan, "paused"), Outcome::HeldPaused);
}

#[tokio::test]
async fn deploys_come_first_in_their_order() {
    let world = World::default();
    world.add_service("api", "a");
    world.add_service("db", "b");
    world.with(|s| {
        s.options.entry("api".into()).or_default().after = vec!["db".into()];
        s.options.entry("db".into()).or_default().sync = SyncPolicy::Manual;
        s.incoming = Some(incoming(&[
            ("api/f", ChangeKind::Modified),
            ("db/f", ChangeKind::Modified),
        ]));
    });
    let plan = world.synchronizer().preview().await.unwrap().unwrap();
    let names: Vec<_> = plan.services.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["api", "db"]);
}

#[tokio::test]
async fn reports_new_and_removed_services() {
    let world = World::default();
    world.add_service("old", "a");
    world.with(|s| {
        s.incoming = Some(incoming(&[
            ("old/docker-compose.yml", ChangeKind::Deleted),
            ("fresh/docker-compose.yml", ChangeKind::Added),
            ("fresh/.env", ChangeKind::Added),
        ]));
    });
    let plan = world.synchronizer().preview().await.unwrap().unwrap();
    assert_eq!(outcome(&plan, "fresh"), Outcome::New);
    assert_eq!(outcome(&plan, "old"), Outcome::Removed);
    let fresh = plan.services.iter().find(|s| s.name == "fresh").unwrap();
    assert_eq!(fresh.files, ["fresh/docker-compose.yml", "fresh/.env"]);
}

#[tokio::test]
async fn a_rewritten_upstream_is_flagged() {
    let world = World::default();
    world.add_service("web", "a");
    world.with(|s| {
        let mut i = incoming(&[("web/f", ChangeKind::Modified)]);
        i.rewritten = true;
        s.incoming = Some(i);
    });
    assert!(
        world
            .synchronizer()
            .preview()
            .await
            .unwrap()
            .unwrap()
            .rewritten
    );
}

#[tokio::test]
async fn a_git_failure_is_reported() {
    let world = World::default();
    world.with(|s| s.failing.push("git incoming".into()));
    assert!(world.synchronizer().preview().await.is_err());
}
