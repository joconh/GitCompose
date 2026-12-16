//! The agent's real Bitwarden flow against a real vault and a real `bw`:
//! `cargo test -p git-compose-adapters --test bitwarden_live -- --ignored`
//!
//! Needs GC_BW_PROGRAM, GC_BW_SERVER, GC_BW_CLIENTID, GC_BW_CLIENTSECRET,
//! GC_BW_PASSWORD and GC_BW_ITEM (a login item that has a password). Optional:
//! GC_BW_INSECURE_TLS=true, GC_BW_CA_FILE.
//!
//! Set BITWARDENCLI_APPDATA_DIR to an empty directory first: the CLI keeps its
//! login there and this test logs in and out. Secrets are never printed.
use std::env;

use git_compose_adapters::bitwarden::{BitwardenCli, BitwardenConfig};
use git_compose_application::ports::SecretStore;

fn var(name: &str) -> String {
    env::var(name).unwrap_or_else(|_| panic!("{name} is not set"))
}

fn config() -> BitwardenConfig {
    BitwardenConfig {
        program: var("GC_BW_PROGRAM").into(),
        server: Some(var("GC_BW_SERVER")),
        client_id: Some(var("GC_BW_CLIENTID")),
        client_secret: Some(var("GC_BW_CLIENTSECRET")),
        password: Some(var("GC_BW_PASSWORD")),
        insecure_tls: env::var("GC_BW_INSECURE_TLS").is_ok_and(|v| v == "true"),
        ca_file: env::var("GC_BW_CA_FILE").ok(),
        ..BitwardenConfig::default()
    }
}

#[tokio::test]
#[ignore = "needs a vault"]
async fn the_agents_vault_flow_works_with_this_cli() {
    let item = var("GC_BW_ITEM");
    let agent = BitwardenCli::new(config());

    agent.refresh().await.expect("login, unlock and sync");
    let found = agent
        .item(&item)
        .await
        .expect("lookup")
        .expect("the item exists");
    assert!(
        found.field("password").is_some_and(|p| !p.is_empty()),
        "item has a password"
    );
    println!(
        "password: {} characters",
        found.field("password").unwrap().chars().count()
    );

    assert!(
        agent
            .item("gc-test-no-such-item")
            .await
            .expect("lookup")
            .is_none(),
        "a missing item is not an error"
    );
    assert!(
        agent.item("--help").await.is_err(),
        "option-like names are refused"
    );

    // Another login in the same data directory, as an operator running `bw` by
    // hand would do, replaces the session the agent holds. It must recover.
    let other = BitwardenCli::new(config());
    other.refresh().await.expect("second login");
    let again = agent
        .item(&item)
        .await
        .expect("lookup after the session changed");
    // Not assert_eq!: vault items have no Debug, so a secret cannot be printed.
    assert!(again == Some(found), "the same item after recovering");

    // And a refresh after all that still works.
    agent.refresh().await.expect("sync again");
}
