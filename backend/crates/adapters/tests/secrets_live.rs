//! Real `docker compose` with awkward secrets: `cargo test -- --ignored`.
//! Creates only `gc-test-*` resources.
use std::collections::HashMap;
use std::fs;
use std::process::Command;

use git_compose_adapters::compose::ComposeCli;
use git_compose_application::ports::{ComposeRunner, Injection, ServiceDefinition};
use git_compose_domain::secrets::{Placeholder, externalize};

const PROJECT: &str = "gc-test-secrets";

const COMPOSE: &str = r#"services:
  app:
    image: alpine:3.20
    container_name: gc-test-secrets-app
    command: ["sleep", "600"]
    environment:
      PLAIN: <bw:s:quotes>
      DOUBLE: "<bw:s:dollars>"
      SINGLE: '<bw:s:lines>'
      EMBEDDED: prefix-<bw:s:unicode>-suffix
      REUSED: <bw:s:quotes>
    labels:
      gc.list: "<bw:s:shell>"
      gc.map: "<bw:s:dollars>"
"#;

fn secret(field: &str) -> Option<String> {
    Some(
        match field {
            "quotes" => r#"p"a'ss #word: \ back"#,
            "dollars" => "p$$w0rd $HOME ${HOME} $",
            "lines" => "line one\nline two",
            "unicode" => "pässwörd✓",
            "shell" => "$(echo hi) `echo hi` ${PATH:-x}",
            _ => return None,
        }
        .to_string(),
    )
}

struct Cleanup;

impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = Command::new("docker")
            .args(["rm", "-fv", "gc-test-secrets-app"])
            .output();
        let _ = Command::new("docker")
            .args(["network", "rm", "gc-test-secrets_default"])
            .output();
    }
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn awkward_secrets_reach_the_container_exactly_as_stored() {
    let _cleanup = Cleanup;
    let dir = tempfile::Builder::new()
        .prefix("gc-test-")
        .tempdir()
        .unwrap();
    let root = dir.path().join(PROJECT);
    fs::create_dir_all(&root).unwrap();
    let file = root.join("docker-compose.yml");
    fs::write(&file, COMPOSE).unwrap();

    let resolved = externalize(COMPOSE, |p: &Placeholder| secret(&p.field)).unwrap();
    let service = ServiceDefinition {
        name: PROJECT.into(),
        directory: PROJECT.into(),
        compose_path: file.to_str().unwrap().into(),
    };
    let run = ComposeCli::new("docker")
        .up(
            &service,
            Some(Injection {
                content: resolved.content,
                variables: resolved.variables,
            }),
            false,
        )
        .await
        .unwrap();
    assert_eq!(run.failure, None, "{}", run.output);

    let inspect = Command::new("docker")
        .args([
            "inspect",
            "gc-test-secrets-app",
            "--format",
            "{{json .Config}}",
        ])
        .output()
        .unwrap();
    let config: serde_json::Value = serde_json::from_slice(&inspect.stdout).unwrap();
    let env: HashMap<String, String> = config["Env"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e.as_str()?.split_once('='))
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();

    assert_eq!(env["PLAIN"], secret("quotes").unwrap());
    assert_eq!(env["DOUBLE"], secret("dollars").unwrap());
    assert_eq!(env["SINGLE"], secret("lines").unwrap());
    assert_eq!(env["EMBEDDED"], "prefix-pässwörd✓-suffix");
    assert_eq!(env["REUSED"], secret("quotes").unwrap());
    assert_eq!(config["Labels"]["gc.list"], secret("shell").unwrap());
    assert_eq!(config["Labels"]["gc.map"], secret("dollars").unwrap());
    // The file on disk never held any of it.
    assert!(!fs::read_to_string(&file).unwrap().contains("p$$w0rd"));
    assert!(
        std::fs::read_dir(&root)
            .unwrap()
            .filter_map(|e| e.ok())
            .all(|e| !e
                .file_name()
                .to_string_lossy()
                .starts_with("docker-compose-tmp")),
        "the secrets file was left behind"
    );
}
