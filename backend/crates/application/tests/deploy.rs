mod support;

use git_compose_application::error::Error;
use support::*;

#[tokio::test]
async fn deploys_a_plain_service_without_touching_the_vault() {
    let world = World::default();
    world.add_service("web", "image: nginx");
    world.deployer().deploy("web").await.unwrap();
    assert!(!world.happened("vault"));
    assert_eq!(world.with(|s| s.uploaded.clone()), vec![None]);
    assert!(world.happened("notify ok: Deployed successfully:\n`web`"));
}

#[tokio::test]
async fn injects_secrets_after_refreshing_the_vault() {
    let world = World::default();
    world.add_service("web", "pw: <bw:db:password>");
    world.with(|s| s.vault.insert("db".into(), secret("s3cret")));
    world.deployer().deploy("web").await.unwrap();
    assert!(world.position("vault refresh") < world.position("vault item db"));
    let injection = world.with(|s| s.uploaded[0].clone()).unwrap();
    // The file handed to Compose never holds the secret.
    assert_eq!(injection.content, "pw: ${GIT_COMPOSE_SECRET_0}");
    assert_eq!(
        injection.variables,
        [("GIT_COMPOSE_SECRET_0".to_string(), "s3cret".to_string())]
    );
}

#[tokio::test]
async fn refuses_to_deploy_with_an_unresolved_secret() {
    let world = World::default();
    world.add_service("web", "pw: <bw:gone:password>");
    let error = world.deployer().deploy("web").await.unwrap_err();
    assert_eq!(
        error,
        Error::Invalid("Unresolved secrets: <bw:gone:password>".into())
    );
    assert!(!world.happened("up "));
    assert!(world.happened("notify error: Deployment failed for `web`"));
}

#[tokio::test]
async fn a_stale_vault_does_not_block_the_deploy() {
    let world = World::default();
    world.add_service("web", "pw: <bw:db:password>");
    world.with(|s| {
        s.vault.insert("db".into(), secret("x"));
        s.failing.push("vault refresh".into());
    });
    world.deployer().deploy("web").await.unwrap();
}

#[tokio::test]
async fn reports_a_compose_failure() {
    let world = World::default();
    world.add_service("web", "image: nginx");
    world.with(|s| s.failing.push("up web".into()));
    assert!(world.deployer().deploy("web").await.is_err());
    assert!(world.happened("notify error: Deployment failed for `web`"));
}

#[tokio::test]
async fn unknown_services_are_not_found() {
    let error = World::default()
        .deployer()
        .deploy("nope")
        .await
        .unwrap_err();
    assert_eq!(error, Error::NotFound("Service nope".into()));
}

#[test]
fn an_injection_never_prints_its_secrets() {
    let injection = git_compose_application::ports::Injection {
        content: "pw: ${GIT_COMPOSE_SECRET_0}".into(),
        variables: vec![("GIT_COMPOSE_SECRET_0".into(), "s3cret".into())],
    };
    let shown = format!("{injection:?}");
    assert!(!shown.contains("s3cret"), "{shown}");
    assert!(shown.contains("GIT_COMPOSE_SECRET_0"));
}
