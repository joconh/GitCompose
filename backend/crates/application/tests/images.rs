mod support;

use support::*;

/// "web" runs nginx:1 and holds digest d1; the registry says `remote`.
fn world(remote: &str) -> World {
    let world = World::default();
    world.add_service("web", "services: {}");
    world.with(|s| {
        s.service_images
            .insert("web".into(), vec!["nginx:1".into()]);
        s.local_digests
            .insert("nginx:1".into(), vec!["sha256:d1".into()]);
        s.remote_digests.insert("nginx:1".into(), remote.into());
    });
    world
}

#[tokio::test]
async fn names_the_images_the_registry_has_a_newer_digest_for() {
    let updates = world("sha256:d2").image_updates().all().await.unwrap();
    assert_eq!(updates.len(), 1);
    assert_eq!(updates[0].service, "web");
    assert_eq!(updates[0].images, ["nginx:1"]);
}

#[tokio::test]
async fn says_nothing_about_an_image_that_is_up_to_date() {
    assert!(
        world("sha256:d1")
            .image_updates()
            .all()
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn images_pinned_by_digest_are_not_looked_up() {
    let world = world("sha256:d2");
    world.with(|s| {
        s.service_images.insert(
            "web".into(),
            vec!["nginx@sha256:d1".into(), "${IMG}".into()],
        );
    });
    assert!(world.image_updates().all().await.unwrap().is_empty());
    assert!(!world.happened("registry"));
}

#[tokio::test]
async fn a_registry_that_cannot_be_reached_hides_that_image_only() {
    let world = world("sha256:d2");
    world.with(|s| {
        s.service_images
            .insert("web".into(), vec!["private/app:1".into(), "nginx:1".into()]);
        s.failing.push("registry private/app:1".into());
    });
    let updates = world.image_updates().all().await.unwrap();
    assert_eq!(updates[0].images, ["nginx:1"]);
}

#[tokio::test]
async fn asks_the_registry_once_per_image_for_a_while() {
    let world = world("sha256:d2");
    let updates = world.image_updates();
    updates.all().await.unwrap();
    updates.all().await.unwrap();
    assert_eq!(
        world
            .events()
            .iter()
            .filter(|e| *e == "registry nginx:1")
            .count(),
        1
    );
    // Long enough later, it asks again.
    world.with(|s| s.clock = Some("2026-03-10T16:00:00Z".parse().unwrap()));
    updates.all().await.unwrap();
    assert_eq!(
        world
            .events()
            .iter()
            .filter(|e| *e == "registry nginx:1")
            .count(),
        2
    );
}

#[tokio::test]
async fn two_services_sharing_an_image_ask_once() {
    let world = world("sha256:d2");
    world.add_service("api", "services: {}");
    world.with(|s| {
        s.service_images
            .insert("api".into(), vec!["nginx:1".into()]);
    });
    let updates = world.image_updates().all().await.unwrap();
    assert_eq!(updates.len(), 2);
    assert_eq!(
        world
            .events()
            .iter()
            .filter(|e| *e == "registry nginx:1")
            .count(),
        1
    );
}
