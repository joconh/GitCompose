//! The registry's digest for a tag is one of the digests the local copy has,
//! and an image never pulled has none: `cargo test -- --ignored`. Needs Docker
//! and access to Docker Hub.
use std::process::Command;

use git_compose_adapters::docker::DockerEngine;
use git_compose_application::ports::ImageRegistry;

#[tokio::test]
#[ignore = "needs Docker and the internet"]
async fn the_registry_digest_matches_the_pulled_image() {
    let pulled = Command::new("docker")
        .args(["pull", "-q", "alpine:3.20"])
        .output()
        .unwrap();
    assert!(pulled.status.success());
    let docker = DockerEngine::connect().unwrap();
    let local = docker.local_digests("alpine:3.20").await.unwrap();
    let remote = docker.remote_digest("alpine:3.20").await.unwrap();
    assert!(remote.starts_with("sha256:"), "{remote}");
    assert!(local.contains(&remote), "{local:?} does not hold {remote}");
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn an_image_that_is_not_here_has_no_local_digests() {
    let docker = DockerEngine::connect().unwrap();
    let local = docker
        .local_digests("gc-test-never-pulled.invalid/nothing:0")
        .await
        .unwrap();
    assert!(local.is_empty());
}
