//! The `bw` and `docker compose` adapters against stub executables.
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use git_compose_adapters::bitwarden::{BitwardenCli, BitwardenConfig};
use git_compose_adapters::compose::ComposeCli;
use git_compose_application::ports::{ComposeRunner, Injection, SecretStore, ServiceDefinition};

/// Linux refuses to run a file that some process still has open for writing
/// (`ETXTBSY`). Tests run on several threads, and one that forks while this
/// helper has the file open hands the child a copy of the descriptor, held until
/// the child runs its own program. So the script is run once, harmlessly, until
/// that works: from then on nothing holds it open, and no new holder can appear,
/// since the file was closed before any later fork.
fn script(dir: &Path, body: &str) -> PathBuf {
    const ETXTBSY: i32 = 26;
    let path = dir.join("stub.sh");
    fs::write(
        &path,
        format!("#!/bin/sh\n[ -n \"$GC_WARMUP\" ] && exit 0\n{body}\n"),
    )
    .unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    for _ in 0..2000 {
        match Command::new(&path).env("GC_WARMUP", "1").status() {
            Err(e) if e.raw_os_error() == Some(ETXTBSY) => {
                std::thread::sleep(std::time::Duration::from_millis(1))
            }
            result => {
                result.unwrap();
                return path;
            }
        }
    }
    panic!("{} stayed busy", path.display());
}

const FAKE_BW: &str = r#"
LOG="$(dirname "$0")/calls"
echo "$* insecure=${NODE_TLS_REJECT_UNAUTHORIZED:-no} session=${BW_SESSION:-}" >> "$LOG"
case "$1 $2 $3" in
  "unlock --passwordenv BW_PASSWORD") echo "session-$BW_PASSWORD" ;;
  "get item db") echo '{"login":{"username":"u","password":"p"},"fields":[{"name":"API_KEY","value":"12345"}]}' ;;
  "get item gone") echo "Not found." >&2; exit 1 ;;
  "get item broken") echo "server unreachable" >&2; exit 1 ;;
esac
"#;

fn bitwarden(dir: &Path, insecure: bool) -> BitwardenCli {
    BitwardenCli::new(BitwardenConfig {
        program: script(dir, FAKE_BW),
        server: Some("https://vault.example".into()),
        client_id: Some("id".into()),
        client_secret: Some("secret".into()),
        password: Some("hunter2".into()),
        session: None,
        insecure_tls: insecure,
        ca_file: None,
        ..BitwardenConfig::default()
    })
}

fn calls(dir: &Path) -> String {
    fs::read_to_string(dir.join("calls")).unwrap()
}

#[tokio::test]
async fn unlocks_once_and_reads_items() {
    let dir = tempfile::tempdir().unwrap();
    let bw = bitwarden(dir.path(), false);
    let item = bw.item("db").await.unwrap().unwrap();
    assert_eq!(item.field("password"), Some("p"));
    assert_eq!(item.field("API_KEY"), Some("12345"));
    bw.item("db").await.unwrap();

    let calls = calls(dir.path());
    assert!(calls.contains("config server https://vault.example"));
    assert!(calls.contains("login --apikey"));
    assert_eq!(calls.matches("unlock").count(), 1);
    assert!(calls.contains("session=session-hunter2"));
    // The password travels in the environment, never as an argument.
    assert!(!calls.contains("unlock hunter2"));
    assert!(calls.contains("insecure=no"));
}

#[tokio::test]
async fn tls_verification_is_only_disabled_on_request() {
    let dir = tempfile::tempdir().unwrap();
    bitwarden(dir.path(), true).refresh().await.unwrap();
    assert!(calls(dir.path()).contains("sync --nointeraction insecure=0"));
}

#[tokio::test]
async fn distinguishes_a_missing_item_from_a_failure() {
    let dir = tempfile::tempdir().unwrap();
    let bw = bitwarden(dir.path(), false);
    assert!(bw.item("gone").await.unwrap().is_none());
    assert!(bw.item("broken").await.is_err());
    assert!(bw.item("--help").await.is_err());
}

#[tokio::test]
async fn an_unconfigured_vault_fails_with_a_clear_message() {
    let bw = BitwardenCli::new(BitwardenConfig::default());
    let error = bw.item("db").await.err().unwrap();
    assert!(error.to_string().contains("BW_HOST"), "{error}");
}

const FAKE_DOCKER: &str = r#"
OUT="$(dirname "$0")"
echo "$*" > "$OUT/args"
pwd > "$OUT/cwd"
cp "$3" "$OUT/used"
printf %s "$GIT_COMPOSE_SECRET_0" > "$OUT/secret_seen"
ls -l "$3" | cut -c1-10 > "$OUT/mode"
echo "pulling web"
echo "warning: slow" >&2
test ! -e "$OUT/fail"
"#;

fn service(dir: &Path) -> ServiceDefinition {
    let web = dir.join("web");
    fs::create_dir_all(&web).unwrap();
    fs::write(web.join("docker-compose.yml"), "original").unwrap();
    ServiceDefinition {
        name: "web".into(),
        directory: "web".into(),
        compose_path: web.join("docker-compose.yml").to_str().unwrap().into(),
    }
}

#[tokio::test]
async fn runs_compose_up_in_the_service_directory() {
    let dir = tempfile::tempdir().unwrap();
    let compose = ComposeCli::new(script(dir.path(), FAKE_DOCKER));
    let web = service(dir.path());
    compose.up(&web, None, false).await.unwrap();
    let args = fs::read_to_string(dir.path().join("args")).unwrap();
    assert_eq!(
        args.trim(),
        format!("compose -f {} up -d --remove-orphans", web.compose_path)
    );
    assert!(
        fs::read_to_string(dir.path().join("cwd"))
            .unwrap()
            .trim()
            .ends_with("web")
    );
}

/// The secrets file has a unique name per call; none may be left behind.
fn assert_no_injected_file(directory: &Path) {
    let left: Vec<_> = fs::read_dir(directory)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("docker-compose-tmp"))
        .collect();
    assert!(left.is_empty(), "left behind: {left:?}");
}

fn injection() -> Injection {
    Injection {
        content: "pw: ${GIT_COMPOSE_SECRET_0}".into(),
        variables: vec![("GIT_COMPOSE_SECRET_0".into(), "p$$w\"rd\n#x".into())],
    }
}

#[tokio::test]
async fn secrets_travel_in_the_environment_and_never_touch_the_disk() {
    for fail in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let compose = ComposeCli::new(script(dir.path(), FAKE_DOCKER));
        let web = service(dir.path());
        if fail {
            fs::write(dir.path().join("fail"), "").unwrap();
        }
        let run = compose.up(&web, Some(injection()), false).await.unwrap();
        assert_eq!(run.failure.is_some(), fail);
        // The secret reached the process, exactly as given...
        assert_eq!(
            fs::read_to_string(dir.path().join("secret_seen")).unwrap(),
            "p$$w\"rd\n#x"
        );
        // ...but the file it was given only has the variable reference.
        let used = fs::read_to_string(dir.path().join("used")).unwrap();
        assert_eq!(used, "pw: ${GIT_COMPOSE_SECRET_0}");
        assert_eq!(
            fs::read_to_string(dir.path().join("mode")).unwrap().trim(),
            "-rw-------"
        );
        assert_no_injected_file(&dir.path().join("web"));
    }
}

#[tokio::test]
async fn an_error_never_contains_a_secret() {
    let dir = tempfile::tempdir().unwrap();
    let compose = ComposeCli::new(script(dir.path(), FAKE_DOCKER));
    fs::write(dir.path().join("fail"), "").unwrap();
    let run = compose
        .up(&service(dir.path()), Some(injection()), false)
        .await
        .unwrap();
    let failure = run.failure.unwrap();
    assert!(!failure.contains("rd"), "{failure}");
}

#[tokio::test]
async fn captures_what_compose_prints_on_both_streams() {
    let dir = tempfile::tempdir().unwrap();
    let compose = ComposeCli::new(script(dir.path(), FAKE_DOCKER));
    let run = compose.up(&service(dir.path()), None, false).await.unwrap();
    assert_eq!(run.failure, None);
    assert!(run.output.contains("pulling web"), "{}", run.output);
    assert!(run.output.contains("warning: slow"), "{}", run.output);
}

#[tokio::test]
async fn a_failed_run_still_returns_its_output() {
    let dir = tempfile::tempdir().unwrap();
    let compose = ComposeCli::new(script(dir.path(), FAKE_DOCKER));
    fs::write(dir.path().join("fail"), "").unwrap();
    let run = compose.up(&service(dir.path()), None, false).await.unwrap();
    assert!(run.failure.unwrap().starts_with("docker compose failed"));
    assert!(run.output.contains("pulling web"));
}

#[tokio::test]
async fn recreates_the_containers_only_when_asked() {
    let dir = tempfile::tempdir().unwrap();
    let compose = ComposeCli::new(script(dir.path(), FAKE_DOCKER));
    let web = service(dir.path());
    compose.up(&web, None, true).await.unwrap();
    let args = fs::read_to_string(dir.path().join("args")).unwrap();
    assert_eq!(
        args.trim(),
        format!(
            "compose -f {} up -d --remove-orphans --force-recreate",
            web.compose_path
        )
    );
}

const FAKE_CONFIG: &str = r#"
OUT="$(dirname "$0")"
echo "$*" > "$OUT/args"
printf %s "$GIT_COMPOSE_SECRET_0" > "$OUT/secret_seen"
echo 'level=warning msg="The \"V\" variable is not set"' >&2
test ! -e "$OUT/fail" || { echo "services.web.image: secret-value" >&2; exit 1; }
echo "web aaa111"
echo "db bbb222"
"#;

#[tokio::test]
async fn reads_the_hash_of_every_service() {
    let dir = tempfile::tempdir().unwrap();
    let compose = ComposeCli::new(script(dir.path(), FAKE_CONFIG));
    let web = service(dir.path());
    let hashes = compose
        .config_hashes(&web, Some(injection()))
        .await
        .unwrap();
    assert_eq!(hashes["web"], "aaa111");
    assert_eq!(hashes["db"], "bbb222");
    assert_eq!(hashes.len(), 2);
    let args = fs::read_to_string(dir.path().join("args")).unwrap();
    assert!(args.trim().ends_with("config --hash *"), "{args}");
    // It sees the same secrets `up` would, and leaves no file behind.
    assert_eq!(
        fs::read_to_string(dir.path().join("secret_seen")).unwrap(),
        "p$$w\"rd\n#x"
    );
    assert_no_injected_file(&dir.path().join("web"));
}

#[tokio::test]
async fn a_failing_config_is_an_error_that_does_not_echo_the_output() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("fail"), "").unwrap();
    let compose = ComposeCli::new(script(dir.path(), FAKE_CONFIG));
    let error = compose
        .config_hashes(&service(dir.path()), None)
        .await
        .unwrap_err();
    assert!(!error.to_string().contains("secret-value"), "{error}");
}

#[tokio::test]
async fn a_compose_command_that_hangs_is_killed_and_reported() {
    let dir = tempfile::tempdir().unwrap();
    let compose = ComposeCli::new(script(dir.path(), "sleep 30"))
        .with_timeout(std::time::Duration::from_millis(200));
    let web = service(dir.path());
    let started = std::time::Instant::now();

    let up = compose.up(&web, Some(injection()), false).await.unwrap();
    assert!(up.failure.unwrap().contains("took longer"));
    assert_no_injected_file(&dir.path().join("web"));
    let down = compose.down("web").await.unwrap();
    assert!(down.failure.unwrap().contains("took longer"));
    let hook = compose
        .run_hook(&web, None, "app", &["true".to_string()])
        .await
        .unwrap();
    assert!(hook.failure.unwrap().contains("took longer"));
    let config = compose.config_hashes(&web, None).await.err().unwrap();
    assert!(config.to_string().contains("took longer"), "{config}");
    assert!(started.elapsed() < std::time::Duration::from_secs(10));
}

#[tokio::test]
async fn a_vault_call_that_hangs_is_killed_and_reported() {
    let dir = tempfile::tempdir().unwrap();
    let bw = BitwardenCli::new(BitwardenConfig {
        program: script(dir.path(), "sleep 30"),
        server: Some("https://vault.example".into()),
        password: Some("hunter2".into()),
        timeout: std::time::Duration::from_millis(200),
        ..BitwardenConfig::default()
    });
    let started = std::time::Instant::now();
    let error = bw.item("db").await.err().unwrap();
    assert!(error.to_string().contains("took longer"), "{error}");
    assert!(started.elapsed() < std::time::Duration::from_secs(10));
}
