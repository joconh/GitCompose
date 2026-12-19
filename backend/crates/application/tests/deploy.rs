mod support;

use git_compose_application::error::Error;
use git_compose_domain::deploy::{DeployRecord, Outcome, Trigger};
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

fn records(world: &World) -> Vec<DeployRecord> {
    world.with(|s| s.records.clone())
}

#[tokio::test]
async fn records_a_successful_deploy() {
    let world = World::default();
    world.add_service("web", "image: nginx");
    world.deployer().deploy("web").await.unwrap();
    let [record] = records(&world).try_into().unwrap();
    assert_eq!(record.service, "web");
    assert_eq!(record.commit, "abc123");
    assert_eq!(record.trigger, Trigger::Manual);
    assert_eq!(record.outcome, Outcome::Succeeded);
    assert_eq!(record.output, "");
}

#[tokio::test]
async fn records_why_a_deploy_failed() {
    let world = World::default();
    world.add_service("web", "image: nginx");
    world.with(|s| s.failing.push("up web".into()));
    world.deployer().deploy("web").await.unwrap_err();
    let [record] = records(&world).try_into().unwrap();
    assert_eq!(record.outcome, Outcome::Failed);
    assert_eq!(record.output, "up web failed");
}

#[tokio::test]
async fn a_deploy_stopped_before_compose_is_recorded_too() {
    let world = World::default();
    world.add_service("web", "pw: <bw:gone:password>");
    world.deployer().deploy("web").await.unwrap_err();
    let [record] = records(&world).try_into().unwrap();
    assert_eq!(record.outcome, Outcome::Failed);
    assert_eq!(record.output, "Unresolved secrets: <bw:gone:password>");
}

#[tokio::test]
async fn a_deploy_the_caller_names_a_trigger_for_keeps_it() {
    let world = World::default();
    world.add_service("web", "image: nginx");
    world
        .deployer()
        .deploy_as("web", Trigger::Retry)
        .await
        .unwrap();
    assert_eq!(records(&world)[0].trigger, Trigger::Retry);
}

#[tokio::test]
async fn a_deploy_that_cannot_be_written_to_the_history_still_succeeds() {
    let world = World::default();
    world.add_service("web", "image: nginx");
    world.with(|s| s.failing.push("history record".into()));
    world.deployer().deploy("web").await.unwrap();
    assert!(world.happened("up web"));
}

#[tokio::test]
async fn an_unknown_service_leaves_no_record() {
    let world = World::default();
    world.deployer().deploy("ghost").await.unwrap_err();
    assert!(records(&world).is_empty());
}

#[tokio::test]
async fn records_what_compose_printed() {
    let world = World::default();
    world.add_service("web", "image: nginx");
    world.with(|s| s.compose_output = "Container web  Started".into());
    world.deployer().deploy("web").await.unwrap();
    assert_eq!(records(&world)[0].output, "Container web  Started");
}

#[tokio::test]
async fn a_failed_compose_keeps_its_output_and_the_reason() {
    let world = World::default();
    world.add_service("web", "image: nginx");
    world.with(|s| {
        s.compose_output = "pull access denied".into();
        s.failing.push("up web".into());
    });
    world.deployer().deploy("web").await.unwrap_err();
    assert_eq!(
        records(&world)[0].output,
        "pull access denied\n\nup web failed"
    );
    // The notification still carries the reason only: output may be long.
    assert!(world.happened("notify error: Deployment failed for `web`:\nup web failed"));
}

#[tokio::test]
async fn secrets_are_scrubbed_from_the_recorded_output() {
    for fail in [false, true] {
        let world = World::default();
        world.add_service("web", "pw: <bw:db:password>");
        world.with(|s| {
            s.vault.insert("db".into(), secret("s3cret"));
            s.compose_output = "connecting with s3cret ok".into();
            if fail {
                s.failing.push("up web".into());
            }
        });
        let _ = world.deployer().deploy("web").await;
        let output = records(&world)[0].output.clone();
        assert!(!output.contains("s3cret"), "{output}");
        assert!(output.contains("connecting with *** ok"), "{output}");
    }
}

#[tokio::test]
async fn a_long_output_is_cut_to_its_end() {
    let world = World::default();
    world.add_service("web", "image: nginx");
    world.with(|s| s.compose_output = "x".repeat(100_000) + "THE END");
    world.deployer().deploy("web").await.unwrap();
    let output = records(&world)[0].output.clone();
    assert!(output.len() < 20_000);
    assert!(output.ends_with("THE END"));
}

#[tokio::test]
async fn variables_from_encrypted_files_reach_compose_as_variables() {
    let world = World::default();
    world.add_service("web", "pw: ${DB_PASSWORD}");
    world.with(|s| {
        s.encrypted
            .insert("web".into(), vec![("DB_PASSWORD".into(), "hunter2".into())]);
    });
    world.deployer().deploy("web").await.unwrap();
    let injection = world.with(|s| s.uploaded[0].clone()).unwrap();
    assert_eq!(injection.content, "pw: ${DB_PASSWORD}");
    assert_eq!(
        injection.variables,
        [("DB_PASSWORD".to_string(), "hunter2".to_string())]
    );
    // Never in what is recorded or sent out.
    assert!(!world.events().iter().any(|e| e.contains("hunter2")));
    assert!(world.with(|s| s.records.iter().all(|r| !r.output.contains("hunter2"))));
}

#[tokio::test]
async fn encrypted_files_and_vault_secrets_work_together_but_may_not_clash() {
    let world = World::default();
    world.add_service("web", "pw: <bw:db:password>\nkey: ${API_KEY}");
    world.with(|s| {
        s.vault.insert(
            "db".into(),
            git_compose_domain::secrets::VaultItem {
                password: Some("vault-pw".into()),
                ..Default::default()
            },
        );
        s.encrypted
            .insert("web".into(), vec![("API_KEY".into(), "k".into())]);
    });
    world.deployer().deploy("web").await.unwrap();
    let injection = world.with(|s| s.uploaded[0].clone()).unwrap();
    assert!(injection.content.contains("${GIT_COMPOSE_SECRET_0}"));
    assert_eq!(injection.variables.len(), 2);
    assert!(
        injection
            .variables
            .contains(&("API_KEY".into(), "k".into()))
    );
}

#[tokio::test]
async fn a_file_that_cannot_be_decrypted_stops_the_deploy() {
    let world = World::default();
    world.add_service("web", "x");
    world.with(|s| s.failing.push("decrypt web".into()));
    assert!(world.deployer().deploy("web").await.is_err());
    assert!(!world.happened("up web"));
}
