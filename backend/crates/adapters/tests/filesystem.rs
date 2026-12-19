use std::fs;
use std::path::Path;

use git_compose_adapters::catalog::FileCatalog;
use git_compose_application::ports::ServiceCatalog;

fn write(root: &Path, file: &str, content: &str) {
    let path = root.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

#[tokio::test]
async fn finds_services_and_ignores_hidden_directories() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "web/docker-compose.yml", "services: {}");
    write(dir.path(), "stacks/db/docker-compose.yml", "services: {}");
    write(dir.path(), ".git/docker-compose.yml", "x");
    write(dir.path(), "docs/README.md", "x");

    let services = FileCatalog::new(dir.path()).list().await.unwrap();
    let found: Vec<_> = services
        .iter()
        .map(|s| (s.name.as_str(), s.directory.as_str()))
        .collect();
    assert_eq!(found, [("db", "stacks/db"), ("web", "web")]);
}

#[tokio::test]
async fn a_missing_work_directory_has_no_services() {
    assert!(
        FileCatalog::new("/nonexistent-dir")
            .list()
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn reads_images_even_with_placeholders_in_the_file() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "db/docker-compose.yml",
        "services:\n  postgres:\n    image: postgres:17\n    environment:\n      P: <bw:a:b>\n",
    );
    let catalog = FileCatalog::new(dir.path());
    let service = catalog.list().await.unwrap().remove(0);
    assert_eq!(
        catalog
            .image_of(&service, "postgres")
            .await
            .unwrap()
            .as_deref(),
        Some("postgres:17")
    );
    assert_eq!(catalog.image_of(&service, "nope").await.unwrap(), None);
}

#[tokio::test]
async fn shows_only_viewable_files_inside_the_service() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "outside.env", "SECRET");
    write(dir.path(), "web/docker-compose.yml", "services: {}");
    write(dir.path(), "web/docker-compose-tmp.yml", "injected secrets");
    write(dir.path(), "web/conf/nginx.conf", "server {}");
    write(dir.path(), "web/.env", "A=1");
    write(dir.path(), "web/logo.png", "png");
    std::os::unix::fs::symlink(
        dir.path().join("outside.env"),
        dir.path().join("web/leak.env"),
    )
    .unwrap();

    let catalog = FileCatalog::new(dir.path());
    let service = catalog.list().await.unwrap().remove(0);
    let files = catalog.read_files(&service).await.unwrap();
    let names: Vec<_> = files.keys().map(String::as_str).collect();
    assert_eq!(names, [".env", "conf/nginx.conf", "docker-compose.yml"]);
}

#[tokio::test]
async fn reads_the_sync_policy_from_labels_in_either_form() {
    use git_compose_domain::policy::SyncPolicy::{Automatic, Manual};
    let cases = [
        ("services:\n  a:\n    image: x\n", Automatic),
        (
            "services:\n  a:\n    labels:\n      gitcompose.sync: manual\n",
            Manual,
        ),
        (
            "services:\n  a:\n    labels:\n      - traefik.enable=true\n      - gitcompose.sync=manual\n",
            Manual,
        ),
        (
            "services:\n  a:\n    labels:\n      gitcompose.sync: automatic\n",
            Automatic,
        ),
        (
            "services:\n  a:\n    labels:\n      gitcompose.sync: manul\n",
            Manual,
        ),
        (
            "services:\n  a:\n    labels:\n      gitcompose.sync: true\n",
            Manual,
        ),
        (
            "services:\n  a:\n    image: x\n  b:\n    labels: [\"gitcompose.sync=manual\"]\n",
            Manual,
        ),
        // Inherited through a merge key, as Compose reads it.
        (
            "x-common: &common\n  labels:\n    gitcompose.sync: manual\nservices:\n  a:\n    <<: *common\n    image: x\n",
            Manual,
        ),
    ];
    for (compose, expected) in cases {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "web/docker-compose.yml", compose);
        let catalog = FileCatalog::new(dir.path());
        let service = catalog.list().await.unwrap().remove(0);
        assert_eq!(
            catalog.options(&service).await.unwrap().sync,
            expected,
            "{compose}"
        );
    }
}

#[tokio::test]
async fn reads_hooks_and_order_with_the_service_that_carries_them() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "web/docker-compose.yml",
        "services:\n  db:\n    image: x\n  app:\n    image: y\n    labels:\n      gitcompose.after: \"db-stack, cache\"\n      gitcompose.pre_deploy: \"php artisan migrate --force\"\n    # the list form works too\n  worker:\n    image: z\n    labels:\n      - gitcompose.post_deploy=sh -c 'echo done'\n",
    );
    let catalog = FileCatalog::new(dir.path());
    let service = catalog.list().await.unwrap().remove(0);
    let options = catalog.options(&service).await.unwrap();
    assert_eq!(options.after, ["db-stack", "cache"]);
    assert_eq!(options.pre_deploy[0].service, "app");
    assert_eq!(options.pre_deploy[0].command, "php artisan migrate --force");
    assert_eq!(options.post_deploy[0].service, "worker");
    assert_eq!(options.post_deploy[0].command, "sh -c 'echo done'");
}

#[tokio::test]
async fn reads_which_services_use_the_network_of_another() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "web/docker-compose.yml",
        "services:\n  vpn:\n    image: x\n  kuma:\n    image: y\n    network_mode: service:vpn\n  plain:\n    image: z\n    network_mode: host\n",
    );
    let catalog = FileCatalog::new(dir.path());
    let service = catalog.list().await.unwrap().remove(0);
    let options = catalog.options(&service).await.unwrap();
    assert_eq!(options.shares_network, ["kuma"]);
}

async fn actions_of(
    files: &[(&str, &str)],
) -> git_compose_application::error::Result<Vec<git_compose_domain::actions::Action>> {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "db/docker-compose.yml", "services: {}");
    for (file, content) in files {
        write(dir.path(), file, content);
    }
    let catalog = FileCatalog::new(dir.path());
    let service = catalog.list().await.unwrap().remove(0);
    catalog.read_actions(&service).await
}

#[tokio::test]
async fn reads_the_actions_of_a_service() {
    let actions = actions_of(&[(
        "db/actions.yml",
        "actions:\n  - name: Vacuum\n    command: psql -c vacuum\n    icon: zap\n  - name: Restart\n    command: docker restart db\n    color: orange\n    confirm: true\n    description: Restarts it\n",
    )])
    .await
    .unwrap();
    assert_eq!(actions.len(), 2);
    assert_eq!(actions[0].icon.as_deref(), Some("zap"));
    assert!(!actions[0].confirm);
    assert!(actions[1].confirm);
    assert_eq!(actions[1].color.as_str(), "orange");
}

#[tokio::test]
async fn a_service_without_a_manifest_has_no_actions() {
    assert!(actions_of(&[]).await.unwrap().is_empty());
    assert!(
        actions_of(&[("db/actions.yml", "")])
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn a_bad_manifest_is_invalid() {
    for content in [
        "actions: nope",
        "actions:\n  - command: x",
        "actions:\n  - name: a",
        "actions:\n  - {name: a, command: x, color: teal}",
        "actions:\n  - {name: a, command: x, confirm: maybe}",
        "actions:\n  - {name: a, command: x}\n  - {name: a, command: y}",
        "actions: [",
    ] {
        let result = actions_of(&[("db/actions.yml", content)]).await;
        assert!(
            matches!(
                result,
                Err(git_compose_application::error::Error::Invalid(_))
            ),
            "{content}: {result:?}"
        );
    }
}

#[cfg(unix)]
#[tokio::test]
async fn a_linked_manifest_is_not_followed() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "db/docker-compose.yml", "services: {}");
    write(
        dir.path(),
        "outside.yml",
        "actions:\n  - {name: a, command: x}",
    );
    std::os::unix::fs::symlink(
        dir.path().join("outside.yml"),
        dir.path().join("db/actions.yml"),
    )
    .unwrap();
    let catalog = FileCatalog::new(dir.path());
    let service = catalog.list().await.unwrap().remove(0);
    assert!(catalog.read_actions(&service).await.unwrap().is_empty());
}

#[tokio::test]
async fn reports_local_files_the_compose_file_needs_and_are_missing() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "web/docker-compose.yml",
        "services:\n  a:\n    image: x\n    env_file:\n      - .env\n      - {path: opt.env, required: false}\n    volumes:\n      - ./data:/data\n      - ./conf/app.conf:/etc/app.conf:ro\n      - named:/n\n      - /abs:/abs\n      - ${DIR}/x:/x\n      - {type: bind, source: ../shared, target: /s}\n",
    );
    write(dir.path(), "web/conf/app.conf", "x");
    let catalog = FileCatalog::new(dir.path());
    let service = catalog.list().await.unwrap().remove(0);
    let missing = catalog
        .missing_local_files(&service.compose_path)
        .await
        .unwrap();
    assert_eq!(missing, ["../shared", "./data", ".env"]);
}

#[cfg(unix)]
#[tokio::test]
async fn an_unreadable_directory_is_an_error_not_a_missing_service() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "web/docker-compose.yml", "services: {}");
    write(dir.path(), "db/docker-compose.yml", "services: {}");
    let locked = dir.path().join("db");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    // Root reads anything; then there is nothing to check.
    let readable = fs::read_dir(&locked).is_ok();
    let result = FileCatalog::new(dir.path()).list().await;
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
    if !readable {
        assert!(result.is_err(), "{result:?}");
    }
}
