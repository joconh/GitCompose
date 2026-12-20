//! The API over in-memory ports.
#[path = "../../application/tests/support/mod.rs"]
mod support;

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use futures::StreamExt;
use git_compose_adapters::http::{ApiState, AuthConfig, router};
use git_compose_application::Deployer;
use serde_json::{Value, json};
use support::*;
use tower::ServiceExt;

const TOKEN: &str = "s3cr3t-token";

fn app(world: &World) -> Router {
    app_with(world, world.deployer())
}

fn app_with(world: &World, deployer: Arc<Deployer>) -> Router {
    app_lasting(world, deployer, Duration::from_secs(3600))
}

fn app_lasting(world: &World, deployer: Arc<Deployer>, session_ttl: Duration) -> Router {
    router(ApiState::new(
        Arc::new(world.synchronizer()),
        deployer.clone(),
        Arc::new(world.inspector()),
        Arc::new(world.statuses_for(deployer.clone())),
        Arc::new(world.deploy_log()),
        Arc::new(world.backups()),
        Arc::new(world.rollbacks()),
        Arc::new(world.image_updates()),
        Arc::new(world.operator()),
        Arc::new(world.actions()),
        world.arc(),
        world.arc(),
        AuthConfig {
            admin_token: TOKEN.into(),
            secure_cookie: false,
            failure_delay: Duration::ZERO,
            session_ttl,
        },
    ))
}

fn request(method: Method, path: &str, cookie: Option<&str>, body: Option<Value>) -> Request<Body> {
    let mut builder = Request::builder().method(method).uri(path);
    if let Some(cookie) = cookie {
        builder = builder.header(header::COOKIE, cookie);
    }
    match body {
        Some(body) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string())),
        None => builder.body(Body::empty()),
    }
    .unwrap()
}

async fn send(app: &Router, request: Request<Body>) -> (StatusCode, Value) {
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn login(app: &Router) -> String {
    let body = json!({ "token": TOKEN });
    let response = app
        .clone()
        .oneshot(request(Method::POST, "/api/v1/session", None, Some(body)))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let cookie = response.headers()[header::SET_COOKIE].to_str().unwrap();
    assert!(cookie.contains("HttpOnly"));
    assert!(cookie.contains("SameSite=Strict"));
    assert!(
        !cookie.contains(TOKEN),
        "the admin token must not be stored in the browser"
    );
    cookie.split(';').next().unwrap().to_string()
}

async fn get(app: &Router, cookie: &str, path: &str) -> (StatusCode, Value) {
    send(app, request(Method::GET, path, Some(cookie), None)).await
}

async fn post(app: &Router, cookie: &str, path: &str) -> (StatusCode, Value) {
    send(app, request(Method::POST, path, Some(cookie), None)).await
}

#[tokio::test]
async fn everything_but_login_needs_a_session() {
    let world = World::default();
    let app = app(&world);
    for (method, path) in [
        (Method::GET, "/api/v1/session"),
        (Method::GET, "/api/v1/status"),
        (Method::GET, "/api/v1/services"),
        (Method::GET, "/api/v1/sync/services"),
        (Method::GET, "/api/v1/services/web/deploys"),
        (Method::GET, "/api/v1/services/web/diff"),
        (Method::POST, "/api/v1/sync"),
        (Method::POST, "/api/v1/sync/preview"),
        (Method::POST, "/api/v1/system/prune"),
        (Method::POST, "/api/v1/services/web/deployments"),
        (Method::DELETE, "/api/v1/services/web/backups/x"),
        (Method::GET, "/api/v1/services/web/actions"),
        (Method::GET, "/api/v1/services/web/actions/runs"),
        (Method::POST, "/api/v1/services/web/actions/x"),
        (Method::GET, "/api/v1/containers/abc/logs"),
    ] {
        for cookie in [None, Some("gc_session=forged")] {
            let (status, body) = send(&app, request(method.clone(), path, cookie, None)).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{method} {path}");
            assert_eq!(body["error"]["code"], "unauthorized");
        }
    }
    assert!(world.events().is_empty());
}

#[tokio::test]
async fn health_needs_no_session_and_reveals_nothing_else() {
    let world = World::default();
    let app = app(&world);
    let (status, body) = send(&app, request(Method::GET, "/api/v1/health", None, None)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({ "status": "ok" }));
    // Only reading is open: anything else on the path is not a route.
    let (status, _) = send(&app, request(Method::POST, "/api/v1/health", None, None)).await;
    assert_ne!(status, StatusCode::OK);
    assert!(world.events().is_empty());
}

#[tokio::test]
async fn rejects_a_wrong_token() {
    let app = app(&World::default());
    let body = json!({ "token": "nope" });
    let (status, _) = send(
        &app,
        request(Method::POST, "/api/v1/session", None, Some(body)),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn logging_out_ends_the_session() {
    let app = app(&World::default());
    let cookie = login(&app).await;
    assert_eq!(
        get(&app, &cookie, "/api/v1/session").await.0,
        StatusCode::NO_CONTENT
    );
    let (status, _) = send(
        &app,
        request(Method::DELETE, "/api/v1/session", Some(&cookie), None),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(
        get(&app, &cookie, "/api/v1/session").await.0,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn a_session_ends_on_the_server_when_its_time_is_up() {
    let world = World::default();
    let app = app_lasting(&world, world.deployer(), Duration::from_millis(50));
    let cookie = login(&app).await;
    assert_eq!(
        get(&app, &cookie, "/api/v1/session").await.0,
        StatusCode::NO_CONTENT
    );
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert_eq!(
        get(&app, &cookie, "/api/v1/session").await.0,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn the_oldest_session_is_closed_when_there_are_too_many() {
    let app = app(&World::default());
    let first = login(&app).await;
    for _ in 0..50 {
        login(&app).await;
    }
    assert_eq!(
        get(&app, &first, "/api/v1/session").await.0,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn refuses_requests_from_another_origin() {
    let world = World::default();
    let app = app(&world);
    let cookie = login(&app).await;
    for (origin, expected) in [
        ("https://evil.example", StatusCode::FORBIDDEN),
        ("http://box:8000", StatusCode::OK),
    ] {
        let mut request = request(Method::POST, "/api/v1/sync", Some(&cookie), None);
        request
            .headers_mut()
            .insert(header::HOST, "box:8000".parse().unwrap());
        request
            .headers_mut()
            .insert(header::ORIGIN, origin.parse().unwrap());
        assert_eq!(send(&app, request).await.0, expected, "{origin}");
    }
}

#[tokio::test]
async fn serves_status_services_and_inspection() {
    let world = World::default();
    world.add_service("web", "<bw:a:password>");
    world.with(|s| s.containers = vec![container("web-1", "web", "running")]);
    let app = app(&world);
    let cookie = login(&app).await;

    let (_, status) = get(&app, &cookie, "/api/v1/status").await;
    assert_eq!(
        status,
        json!({
            "version": env!("CARGO_PKG_VERSION"),
            "is_running": false,
            "last_sync": null,
            "last_commit": null
        })
    );
    let (_, synced) = post(&app, &cookie, "/api/v1/sync").await;
    assert_eq!(
        synced["last_commit"],
        json!({ "hash": "abc123", "message": "latest" })
    );

    let (_, services) = get(&app, &cookie, "/api/v1/services").await;
    assert_eq!(
        services,
        json!([{ "name": "web", "status": "running", "last_updated": null }])
    );
    let (_, sync) = get(&app, &cookie, "/api/v1/sync/services").await;
    // This service's secret is not in the vault, so its hashes cannot be worked out.
    assert_eq!(
        sync,
        json!([{ "name": "web", "state": "unknown", "policy": "automatic", "paused_at": null, "secrets_changed": false }])
    );
    let (_, deploys) = get(&app, &cookie, "/api/v1/services/web/deploys").await;
    assert_eq!(deploys, json!([]));
    let (_, diff) = get(&app, &cookie, "/api/v1/services/web/diff").await;
    assert_eq!(
        diff,
        json!({ "deployed_commit": null, "has_changes": false, "lines": [] })
    );
    let (_, containers) = get(&app, &cookie, "/api/v1/services/web/containers").await;
    assert_eq!(containers[0]["name"], "web-1");
    assert_eq!(containers[0]["migration_enabled"], false);
    let (_, files) = get(&app, &cookie, "/api/v1/services/web/files").await;
    assert_eq!(files["docker-compose.yml"], "<bw:a:password>");
    let (_, secrets) = get(&app, &cookie, "/api/v1/services/web/secrets").await;
    assert_eq!(
        secrets[0],
        json!({
            "placeholder": "<bw:a:password>", "item_id": "a", "field": "password",
            "status": "missing", "error": "Item or field not found in Vault"
        })
    );
}

#[tokio::test]
async fn maps_errors_to_status_codes() {
    let world = World::default();
    world.add_service("web", "x");
    world.with(|s| s.failing.push("up web".into()));
    let app = app(&world);
    let cookie = login(&app).await;

    let (status, body) = get(&app, &cookie, "/api/v1/services/nope/files").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(
        body["error"],
        json!({ "code": "not_found", "message": "Service nope not found" })
    );
    let (status, _) = post(&app, &cookie, "/api/v1/services/web/deployments").await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    let (status, body) = send(
        &app,
        request(
            Method::DELETE,
            "/api/v1/services/web/backups/bad",
            Some(&cookie),
            None,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"]["message"], "Invalid backup name format");
    let (status, _) = post(&app, &cookie, "/api/v1/containers/abc/explode").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = get(&app, &cookie, "/api/v1/nothing-here").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn lists_and_runs_the_actions_of_a_service() {
    use git_compose_domain::actions::Action;
    let world = World::default();
    world.add_service("db", "services: {}");
    world.with(|s| {
        s.actions.insert(
            "db".into(),
            vec![
                Action::new(
                    Some("Optimize (Vacuum)"),
                    Some("zap"),
                    Some("green"),
                    Some("psql -c vacuum"),
                    true,
                    None,
                )
                .unwrap(),
            ],
        );
        s.command_output = "VACUUM".into();
    });
    let app = app(&world);
    let cookie = login(&app).await;

    let (status, actions) = get(&app, &cookie, "/api/v1/services/db/actions").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(actions[0]["name"], "Optimize (Vacuum)");
    assert_eq!(actions[0]["color"], "green");
    assert_eq!(actions[0]["confirm"], true);
    // The command is not sent to the browser.
    assert!(actions[0].get("command").is_none());

    let (status, run) = post(
        &app,
        &cookie,
        "/api/v1/services/db/actions/Optimize%20(Vacuum)",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(run["outcome"], "succeeded");
    assert_eq!(run["output"], "VACUUM");
    assert!(world.happened("command db psql -c vacuum"));

    let (_, runs) = get(&app, &cookie, "/api/v1/services/db/actions/runs").await;
    assert_eq!(runs.as_array().unwrap().len(), 1);

    let (status, _) = post(&app, &cookie, "/api/v1/services/db/actions/nope").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = get(&app, &cookie, "/api/v1/services/nope/actions").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn controls_containers_and_prunes_volumes_only_on_request() {
    let world = World::default();
    let app = app(&world);
    let cookie = login(&app).await;
    let (status, _) = post(&app, &cookie, "/api/v1/containers/abc/restart").await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(world.happened("Restart abc"));

    let (_, usage) = get(&app, &cookie, "/api/v1/system/usage").await;
    assert_eq!(usage["images"], json!({ "count": 2, "bytes": 100 }));

    for (body, expected) in [
        (json!({}), false),
        (json!({ "include_volumes": true }), true),
    ] {
        let (status, report) = send(
            &app,
            request(
                Method::POST,
                "/api/v1/system/prune",
                Some(&cookie),
                Some(body),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(report["reclaimed_bytes"], 15);
        assert_eq!(report["deleted_images"], 3);
        assert_eq!(world.with(|s| s.pruned_volumes), Some(expected));
    }
}

#[tokio::test]
async fn a_deploy_survives_the_client_going_away() {
    let world = World::default();
    world.add_service("web", "x");
    world.with(|s| s.up_takes = Duration::from_millis(200));
    let app = app(&world);
    let cookie = login(&app).await;

    let call = post(&app, &cookie, "/api/v1/services/web/deployments");
    assert!(
        tokio::time::timeout(Duration::from_millis(50), call)
            .await
            .is_err()
    );
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(world.happened("up web"));
}

#[tokio::test]
async fn streams_logs_and_stats_over_websockets() {
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;

    let world = World::default();
    let app = app(&world);
    let cookie = login(&app).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let connect = |path: &str, cookie: Option<&str>| {
        let mut request = format!("ws://{address}{path}")
            .into_client_request()
            .unwrap();
        if let Some(cookie) = cookie {
            request
                .headers_mut()
                .insert("cookie", cookie.parse().unwrap());
        }
        tokio_tungstenite::connect_async(request)
    };

    assert!(connect("/api/v1/containers/abc/logs", None).await.is_err());

    let (mut logs, _) = connect("/api/v1/containers/abc/logs", Some(&cookie))
        .await
        .unwrap();
    assert_eq!(
        logs.next()
            .await
            .unwrap()
            .unwrap()
            .into_text()
            .unwrap()
            .as_str(),
        "line 1\n"
    );
    assert_eq!(
        logs.next()
            .await
            .unwrap()
            .unwrap()
            .into_text()
            .unwrap()
            .as_str(),
        "line 2\n"
    );

    let (mut stats, _) = connect("/api/v1/containers/abc/stats", Some(&cookie))
        .await
        .unwrap();
    let text = stats.next().await.unwrap().unwrap().into_text().unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&text).unwrap(),
        json!({ "cpu": 1.5, "memory": 2, "memory_limit": 3 })
    );
}

#[tokio::test]
async fn completes_the_closing_handshake_when_the_client_leaves() {
    use tokio_tungstenite::tungstenite::Message;
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;

    let world = World::default();
    world.with(|s| s.follow_logs = true);
    let app = app(&world);
    let cookie = login(&app).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let mut request = format!("ws://{address}/api/v1/containers/abc/logs")
        .into_client_request()
        .unwrap();
    request
        .headers_mut()
        .insert("cookie", cookie.parse().unwrap());
    let (mut socket, _) = tokio_tungstenite::connect_async(request).await.unwrap();
    socket.next().await.unwrap().unwrap();

    socket.close(None).await.unwrap();
    let mut acknowledged = false;
    while let Some(message) = socket.next().await {
        acknowledged |= matches!(message.expect("a clean close"), Message::Close(_));
    }
    assert!(acknowledged);
}

#[tokio::test]
async fn signing_out_ends_the_streams_that_session_opened() {
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;

    let world = World::default();
    world.with(|s| s.follow_logs = true);
    let app = app(&world);
    let cookie = login(&app).await;
    let other = login(&app).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn({
        let app = app.clone();
        async move { axum::serve(listener, app).await.unwrap() }
    });
    let open = |cookie: String| async move {
        let mut request = format!("ws://{address}/api/v1/containers/abc/logs")
            .into_client_request()
            .unwrap();
        request
            .headers_mut()
            .insert("cookie", cookie.parse().unwrap());
        let (mut socket, _) = tokio_tungstenite::connect_async(request).await.unwrap();
        socket.next().await.unwrap().unwrap();
        socket
    };
    let mut mine = open(cookie.clone()).await;
    let mut theirs = open(other).await;

    let (status, _) = send(
        &app,
        request(Method::DELETE, "/api/v1/session", Some(&cookie), None),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    // The stream of the session that signed out ends; the other keeps going.
    let ended = tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(message) = mine.next().await {
            if message.is_err() {
                break;
            }
        }
    })
    .await;
    assert!(ended.is_ok(), "the stream outlived its session");
    let still_open = tokio::time::timeout(Duration::from_millis(1500), theirs.next()).await;
    assert!(
        !matches!(still_open, Ok(None) | Ok(Some(Err(_)))),
        "{still_open:?}"
    );
}

#[tokio::test]
async fn a_deploy_during_shutdown_is_unavailable() {
    let world = World::default();
    world.add_service("web", "x");
    let deployer = world.deployer();
    deployer.shutdown().await;
    let app = app_with(&world, deployer);
    let cookie = login(&app).await;
    let (status, body) = post(&app, &cookie, "/api/v1/services/web/deployments").await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["error"]["code"], "unavailable");
}

#[test]
fn describes_itself() {
    let document = git_compose_adapters::http::openapi();
    let paths = document["paths"].as_object().unwrap();
    for path in [
        "/api/v1/session",
        "/api/v1/status",
        "/api/v1/services/{name}/deployments",
        "/api/v1/system/prune",
        "/api/v1/services/{name}/actions",
        "/api/v1/services/{name}/actions/runs",
        "/api/v1/services/{name}/actions/{action}",
    ] {
        assert!(paths.contains_key(path), "{path}");
    }
}

mod metrics {
    use super::*;

    const METRICS_TOKEN: &str = "metrics-token-0123456789";

    fn with_metrics(world: &World) -> Router {
        let state = ApiState::new(
            Arc::new(world.synchronizer()),
            world.deployer(),
            Arc::new(world.inspector()),
            Arc::new(world.statuses_for(world.deployer())),
            Arc::new(world.deploy_log()),
            Arc::new(world.backups()),
            Arc::new(world.rollbacks()),
            Arc::new(world.image_updates()),
            Arc::new(world.operator()),
            Arc::new(world.actions()),
            world.arc(),
            world.arc(),
            AuthConfig {
                admin_token: TOKEN.into(),
                secure_cookie: false,
                failure_delay: Duration::ZERO,
                session_ttl: Duration::from_secs(3600),
            },
        );
        router(state.with_metrics(METRICS_TOKEN))
    }

    async fn scrape(app: &Router, authorization: Option<&str>) -> (StatusCode, String) {
        let mut builder = Request::builder().uri("/api/v1/metrics");
        if let Some(value) = authorization {
            builder = builder.header(header::AUTHORIZATION, value);
        }
        let response = app
            .clone()
            .oneshot(builder.body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, String::from_utf8(bytes.to_vec()).unwrap())
    }

    #[tokio::test]
    async fn needs_its_own_token_and_exists_only_when_one_is_set() {
        let world = World::default();
        let app = with_metrics(&world);
        for authorization in [None, Some("Bearer nope"), Some(METRICS_TOKEN)] {
            assert_eq!(
                scrape(&app, authorization).await.0,
                StatusCode::UNAUTHORIZED
            );
        }
        // A session is not enough, and the admin token is not the metrics token.
        let bearer = format!("Bearer {TOKEN}");
        assert_eq!(
            scrape(&app, Some(&bearer)).await.0,
            StatusCode::UNAUTHORIZED
        );

        let without = super::app(&world);
        let cookie = login(&without).await;
        assert_eq!(
            get(&without, &cookie, "/api/v1/metrics").await.0,
            StatusCode::NOT_FOUND
        );
    }

    #[tokio::test]
    async fn describes_the_agent_and_each_service_in_prometheus_text() {
        let world = World::default();
        world.add_service("we\"b", "services: {}");
        let app = with_metrics(&world);
        let bearer = format!("Bearer {METRICS_TOKEN}");
        let (status, text) = scrape(&app, Some(&bearer)).await;
        assert_eq!(status, StatusCode::OK);
        assert!(text.contains("# TYPE gitcompose_info gauge"), "{text}");
        assert!(text.contains(&format!(
            "gitcompose_info{{version=\"{}\"}} 1",
            env!("CARGO_PKG_VERSION")
        )));
        assert!(text.contains("gitcompose_services_error 0"));
        assert!(text.contains("gitcompose_services{state=\"synced\"}"));
        // Every state is listed for a service, one of them set, and the quote is escaped.
        assert_eq!(
            text.matches("gitcompose_service_sync_state{service=\"we\\\"b\"")
                .count(),
            5
        );
        assert!(text.contains("gitcompose_service_paused{service=\"we\\\"b\"} 0"));
    }
}

mod webhook {
    use super::*;
    use git_compose_adapters::http::sign;

    const SECRET: &str = "0123456789abcdef";

    type Case<'a> = (Vec<(&'a str, &'a str)>, &'a [u8]);
    const PUSH: &[u8] = br#"{"ref":"refs/heads/main"}"#;

    fn with_secret(world: &World) -> Router {
        let deployer = world.deployer();
        router(
            ApiState::new(
                Arc::new(world.synchronizer()),
                deployer.clone(),
                Arc::new(world.inspector()),
                Arc::new(world.statuses_for(deployer.clone())),
                Arc::new(world.deploy_log()),
                Arc::new(world.backups()),
                Arc::new(world.rollbacks()),
                Arc::new(world.image_updates()),
                Arc::new(world.operator()),
                Arc::new(world.actions()),
                world.arc(),
                world.arc(),
                AuthConfig {
                    admin_token: TOKEN.into(),
                    secure_cookie: false,
                    failure_delay: Duration::ZERO,
                    session_ttl: Duration::from_secs(3600),
                },
            )
            .with_webhook(SECRET),
        )
    }

    fn hook(headers: &[(&str, &str)], body: &[u8]) -> Request<Body> {
        let mut builder = Request::builder()
            .method(Method::POST)
            .uri("/api/v1/webhook");
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        builder.body(Body::from(body.to_vec())).unwrap()
    }

    async fn status(app: &Router, request: Request<Body>) -> StatusCode {
        app.clone().oneshot(request).await.unwrap().status()
    }

    /// The sync runs after the answer, so give it a moment.
    async fn synced(world: &World) -> bool {
        for _ in 0..100 {
            if world.happened("git update") {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        false
    }

    #[test]
    fn signs_like_the_git_hosts_do() {
        // Computed independently with Python's hmac module.
        assert_eq!(
            sign(SECRET, PUSH),
            "sha256=859e2d6e16fe88dfaf072a7d84e0b2fb5fa89437a89516f3ab66de68497d080e"
        );
    }

    #[tokio::test]
    async fn a_signed_push_starts_a_sync_without_a_session() {
        let world = World::default();
        let app = with_secret(&world);
        let signature = sign(SECRET, PUSH);
        let request = hook(
            &[
                ("x-hub-signature-256", &signature),
                ("x-github-event", "push"),
            ],
            PUSH,
        );
        assert_eq!(status(&app, request).await, StatusCode::ACCEPTED);
        assert!(synced(&world).await);
    }

    #[tokio::test]
    async fn gitea_may_send_the_bare_hex_in_its_own_header() {
        let world = World::default();
        let app = with_secret(&world);
        let signature = sign(SECRET, PUSH);
        let bare = signature.strip_prefix("sha256=").unwrap();
        let request = hook(
            &[("x-gitea-signature", bare), ("x-gitea-event", "push")],
            PUSH,
        );
        assert_eq!(status(&app, request).await, StatusCode::ACCEPTED);
        assert!(synced(&world).await);
    }

    #[tokio::test]
    async fn gitlab_sends_the_secret_as_a_token() {
        let world = World::default();
        let app = with_secret(&world);
        let push = [("x-gitlab-token", SECRET), ("x-gitlab-event", "Push Hook")];
        assert_eq!(status(&app, hook(&push, PUSH)).await, StatusCode::ACCEPTED);
        assert!(synced(&world).await);

        // Other events are acknowledged and ignored; a wrong token is refused.
        let other = [("x-gitlab-token", SECRET), ("x-gitlab-event", "Issue Hook")];
        assert_eq!(status(&app, hook(&other, PUSH)).await, StatusCode::OK);
        let wrong = [
            ("x-gitlab-token", "not-the-secret-0000"),
            ("x-gitlab-event", "Push Hook"),
        ];
        assert_eq!(
            status(&app, hook(&wrong, PUSH)).await,
            StatusCode::UNAUTHORIZED
        );
    }

    #[tokio::test]
    async fn anything_not_signed_with_the_secret_is_refused_and_syncs_nothing() {
        let world = World::default();
        let app = with_secret(&world);
        let good = sign(SECRET, PUSH);
        let other = sign("another-secret-value", PUSH);
        let sha1 = good.replace("sha256=", "sha1=");
        let cases: Vec<Case> = vec![
            (vec![], PUSH),
            (vec![("x-hub-signature-256", &other)], PUSH),
            (vec![("x-hub-signature-256", &good)], br#"{"ref":"x"}"#),
            (vec![("x-hub-signature-256", "sha256=zz")], PUSH),
            (vec![("x-hub-signature-256", "sha256=")], PUSH),
            (vec![("x-hub-signature-256", "")], PUSH),
            (vec![("x-hub-signature-256", &sha1)], PUSH),
            (vec![("x-hub-signature-256", "sha256=abc")], PUSH),
        ];
        for (headers, body) in cases {
            assert_eq!(
                status(&app, hook(&headers, body)).await,
                StatusCode::UNAUTHORIZED,
                "{headers:?}"
            );
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(!world.happened("git update"));
    }

    #[tokio::test]
    async fn a_ping_or_another_event_is_answered_without_a_sync() {
        let world = World::default();
        let app = with_secret(&world);
        for event in ["ping", "issues"] {
            let signature = sign(SECRET, PUSH);
            let request = hook(
                &[
                    ("x-hub-signature-256", &signature),
                    ("x-github-event", event),
                ],
                PUSH,
            );
            assert_eq!(status(&app, request).await, StatusCode::OK, "{event}");
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(!world.happened("git update"));
    }

    #[tokio::test]
    async fn there_is_no_webhook_without_a_secret() {
        let world = World::default();
        let app = app(&world);
        let signature = sign(SECRET, PUSH);
        let request = hook(&[("x-hub-signature-256", &signature)], PUSH);
        assert_eq!(status(&app, request).await, StatusCode::NOT_FOUND);
        assert!(!world.happened("git update"));
    }

    #[tokio::test]
    async fn a_body_over_a_mebibyte_is_refused() {
        let world = World::default();
        let app = with_secret(&world);
        let body = vec![b'x'; 1024 * 1024 + 1];
        let signature = sign(SECRET, &body);
        let request = hook(&[("x-hub-signature-256", &signature)], &body);
        assert_eq!(status(&app, request).await, StatusCode::PAYLOAD_TOO_LARGE);
        assert!(!world.happened("git update"));
    }

    #[tokio::test]
    async fn the_webhook_does_not_open_the_rest_of_the_api() {
        let world = World::default();
        let app = with_secret(&world);
        let signature = sign(SECRET, PUSH);
        let request = Request::builder()
            .method(Method::GET)
            .uri("/api/v1/services")
            .header("x-hub-signature-256", signature)
            .body(Body::empty())
            .unwrap();
        assert_eq!(status(&app, request).await, StatusCode::UNAUTHORIZED);
    }
}

#[tokio::test]
async fn rolls_a_service_back_and_resumes_it() {
    use git_compose_domain::deploy::{DeployRecord, Outcome, Trigger};
    let world = World::default();
    world.add_service("web", "services: {}");
    let at = "2026-03-10T09:00:00Z".parse().unwrap();
    world.with(|s| {
        s.records.push(DeployRecord {
            service: "web".into(),
            commit: "c1".into(),
            trigger: Trigger::Sync,
            started_at: at,
            finished_at: at,
            outcome: Outcome::Succeeded,
            output: String::new(),
        })
    });
    let app = app(&world);
    let cookie = login(&app).await;
    let rollback = |commit: &str| {
        request(
            Method::POST,
            "/api/v1/services/web/rollback",
            Some(&cookie),
            Some(json!({ "commit": commit })),
        )
    };
    let (status, _) = send(&app, rollback("never-deployed")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _) = send(&app, rollback("c1")).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, sync) = get(&app, &cookie, "/api/v1/sync/services").await;
    assert_eq!(sync[0]["paused_at"], "c1");
    let (status, _) = post(&app, &cookie, "/api/v1/services/web/resume").await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, sync) = get(&app, &cookie, "/api/v1/sync/services").await;
    assert_eq!(sync[0]["paused_at"], serde_json::Value::Null);
    let (status, _) = post(&app, &cookie, "/api/v1/services/nope/resume").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn lists_the_services_with_a_newer_image() {
    let world = World::default();
    world.add_service("web", "services: {}");
    world.with(|s| {
        s.service_images
            .insert("web".into(), vec!["nginx:1".into()]);
        s.local_digests
            .insert("nginx:1".into(), vec!["sha256:d1".into()]);
        s.remote_digests
            .insert("nginx:1".into(), "sha256:d2".into());
    });
    let app = app(&world);
    let cookie = login(&app).await;
    let (status, body) = get(&app, &cookie, "/api/v1/images/updates").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!([{ "service": "web", "images": ["nginx:1"] }]));
}

#[tokio::test]
async fn previews_a_sync_without_running_it() {
    let world = World::default();
    world.add_service("web", "a");
    let app = app(&world);
    let cookie = login(&app).await;

    let (status, body) = post(&app, &cookie, "/api/v1/sync/preview").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["up_to_date"], true);
    assert_eq!(body["services"], json!([]));

    world.with(|s| {
        s.incoming = Some(git_compose_application::ports::Incoming {
            commit: git_compose_application::ports::Commit {
                hash: "def456".into(),
                message: "bump".into(),
            },
            changes: vec![(
                "web/nginx.conf".into(),
                git_compose_application::ports::ChangeKind::Modified,
            )],
            rewritten: false,
        })
    });
    let (_, body) = post(&app, &cookie, "/api/v1/sync/preview").await;
    assert_eq!(body["up_to_date"], false);
    assert_eq!(body["from"]["hash"], "abc123");
    assert_eq!(body["to"], json!({ "hash": "def456", "message": "bump" }));
    assert_eq!(
        body["services"],
        json!([{ "name": "web", "action": "recreate", "files": ["web/nginx.conf"] }])
    );
    assert!(!world.happened("up "));
    assert!(!world.happened("git update"));
}
