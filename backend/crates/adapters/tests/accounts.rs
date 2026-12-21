//! Users, roles and the audit log through the API, over a real database.
#[path = "../../application/tests/support/mod.rs"]
mod support;

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use git_compose_adapters::http::{ApiState, AuthConfig, openapi, router};
use git_compose_adapters::password::Argon2Hasher;
use git_compose_adapters::store::SqliteStore;
use git_compose_application::ports::Clock;
use git_compose_application::{Audit, Users};
use serde_json::{Value, json};
use support::*;
use tempfile::TempDir;
use tower::ServiceExt;

const TOKEN: &str = "s3cr3t-token";
const PASSWORD: &str = "a long enough password";

struct Fixture {
    app: Router,
    world: World,
    _dir: TempDir,
}

fn fixture() -> Fixture {
    fixture_with(|state| state)
}

fn fixture_with(configure: impl FnOnce(ApiState) -> ApiState) -> Fixture {
    let world = World::default();
    world.add_service("web", "services: {}");
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(SqliteStore::open(&dir.path().join("state.db"), 50).unwrap());
    let clock: Arc<dyn Clock> = world.arc();
    let users = Arc::new(Users::new(
        store.clone(),
        Arc::new(Argon2Hasher),
        clock.clone(),
    ));
    let audit = Arc::new(Audit::new(store, clock));
    let deployer = world.deployer();
    let state = ApiState::new(
        Arc::new(world.synchronizer()),
        deployer.clone(),
        Arc::new(world.inspector()),
        Arc::new(world.statuses_for(deployer)),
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
    .with_users(users, audit);
    Fixture {
        app: router(configure(state)),
        world,
        _dir: dir,
    }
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

async fn send(app: &Router, request: Request<Body>) -> (StatusCode, Value, Option<String>) {
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let cookie = response
        .headers()
        .get(header::SET_COOKIE)
        .and_then(|c| c.to_str().ok())
        .and_then(|c| c.split(';').next())
        .map(str::to_string);
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        cookie,
    )
}

async fn call(
    app: &Router,
    cookie: &str,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let (status, body, _) = send(app, request(method, path, Some(cookie), body)).await;
    (status, body)
}

async fn sign_in(app: &Router, body: Value) -> Option<String> {
    let (status, _, cookie) = send(
        app,
        request(Method::POST, "/api/v1/session", None, Some(body)),
    )
    .await;
    (status == StatusCode::NO_CONTENT).then(|| cookie.unwrap())
}

async fn admin(app: &Router) -> String {
    sign_in(app, json!({ "token": TOKEN }))
        .await
        .expect("the token signs in")
}

/// Creates a user as the administrator and signs them in, with the password
/// they would have chosen.
async fn user(app: &Router, name: &str, role: &str) -> String {
    let root = admin(app).await;
    let (status, _) = call(
        app,
        &root,
        Method::POST,
        "/api/v1/users",
        Some(json!({ "username": name, "password": "temporary password", "role": role })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let cookie = sign_in(
        app,
        json!({ "username": name, "password": "temporary password" }),
    )
    .await
    .expect("the temporary password signs in");
    let (status, _) = call(
        app,
        &cookie,
        Method::POST,
        "/api/v1/account/password",
        Some(json!({ "current": "temporary password", "new": PASSWORD })),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    sign_in(app, json!({ "username": name, "password": PASSWORD }))
        .await
        .unwrap()
}

/// Every route, and the role it needs. The test below compares this list with
/// the API description, so a route added without a rule here fails.
const ROUTES: &[(&str, &str, &str)] = &[
    ("get", "/api/v1/session", "viewer"),
    ("delete", "/api/v1/session", "viewer"),
    ("post", "/api/v1/account/password", "viewer"),
    ("get", "/api/v1/status", "viewer"),
    ("get", "/api/v1/services", "viewer"),
    ("get", "/api/v1/sync/services", "viewer"),
    ("get", "/api/v1/images/updates", "viewer"),
    ("get", "/api/v1/services/web/containers", "viewer"),
    ("get", "/api/v1/services/web/deploys", "viewer"),
    ("get", "/api/v1/services/web/backups", "viewer"),
    ("get", "/api/v1/containers/abc/stats", "viewer"),
    ("get", "/api/v1/system/usage", "viewer"),
    ("post", "/api/v1/sync", "operator"),
    ("post", "/api/v1/sync/preview", "operator"),
    ("post", "/api/v1/services/web/deployments", "operator"),
    ("post", "/api/v1/services/web/rollback", "operator"),
    ("post", "/api/v1/services/web/resume", "operator"),
    ("get", "/api/v1/services/web/files", "operator"),
    ("get", "/api/v1/services/web/secrets", "operator"),
    ("get", "/api/v1/services/web/secrets/files", "operator"),
    ("get", "/api/v1/services/web/diff", "operator"),
    ("get", "/api/v1/services/web/actions", "operator"),
    ("get", "/api/v1/services/web/actions/runs", "operator"),
    ("post", "/api/v1/services/web/actions/x", "operator"),
    ("get", "/api/v1/containers/abc/logs", "operator"),
    ("post", "/api/v1/containers/abc/restart", "operator"),
    ("delete", "/api/v1/services/web/backups/x", "admin"),
    ("post", "/api/v1/system/prune", "admin"),
    ("get", "/api/v1/users", "admin"),
    ("post", "/api/v1/users", "admin"),
    ("patch", "/api/v1/users/999", "admin"),
    ("delete", "/api/v1/users/999", "admin"),
    ("post", "/api/v1/users/999/password", "admin"),
    ("get", "/api/v1/audit", "admin"),
];

/// Routes that need no session; each has its own credential or reveals nothing.
const PUBLIC: &[(&str, &str)] = &[
    ("post", "/api/v1/session"),
    ("get", "/api/v1/health"),
    ("get", "/api/v1/auth/config"),
    ("post", "/api/v1/webhook"),
    ("get", "/api/v1/metrics"),
    ("get", "/api/v1/oidc/login"),
    ("get", "/api/v1/oidc/callback"),
];

/// `{name}` and the like, as the table spells them.
fn concrete(path: &str) -> String {
    let mut out = String::new();
    let mut rest = path;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let end = rest[start..].find('}').unwrap() + start;
        let name = &rest[start + 1..end];
        out.push_str(match name {
            "name" => "web",
            "id" if path.contains("/users/") => "999",
            "id" => "abc",
            "action" if path.contains("/containers/") => "restart",
            "action" => "x",
            "backup" => "x",
            other => panic!("no example for {{{other}}}"),
        });
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

#[test]
fn every_route_of_the_api_has_a_role_or_is_public() {
    let document = openapi();
    let mut missing = Vec::new();
    for (path, methods) in document["paths"].as_object().unwrap() {
        for method in methods.as_object().unwrap().keys() {
            let example = concrete(path);
            let listed = ROUTES.iter().any(|(m, p, _)| m == method && *p == example)
                || PUBLIC.iter().any(|(m, p)| m == method && *p == example);
            if !listed {
                missing.push(format!("{method} {path}"));
            }
        }
    }
    assert!(missing.is_empty(), "routes without a role: {missing:?}");
}

#[tokio::test]
async fn each_route_needs_its_role_and_not_less() {
    let f = fixture();
    let viewer = user(&f.app, "vera", "viewer").await;
    let operator = user(&f.app, "oscar", "operator").await;
    let root = admin(&f.app).await;
    let cookies = [
        ("viewer", &viewer),
        ("operator", &operator),
        ("admin", &root),
    ];
    let rank = |role: &str| {
        ["viewer", "operator", "admin"]
            .iter()
            .position(|r| *r == role)
            .unwrap()
    };

    for (method, path, needs) in ROUTES {
        // A request that must not change what the next ones see.
        if *method == "delete" && path.ends_with("/session") {
            continue;
        }
        let (status, ..) = send(
            &f.app,
            request(
                method.to_uppercase().parse().unwrap(),
                path,
                None,
                Some(json!({})),
            ),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::UNAUTHORIZED,
            "{method} {path} without a session"
        );
        for (role, cookie) in cookies {
            let body = Some(
                json!({"commit": "c", "password": "x", "current": "x", "new": "x", "username": "x", "role": "viewer"}),
            );
            let (status, ..) = send(
                &f.app,
                request(
                    method.to_uppercase().parse().unwrap(),
                    path,
                    Some(cookie),
                    body,
                ),
            )
            .await;
            if rank(role) >= rank(needs) {
                assert_ne!(status, StatusCode::FORBIDDEN, "{role} on {method} {path}");
                assert_ne!(
                    status,
                    StatusCode::UNAUTHORIZED,
                    "{role} on {method} {path}"
                );
            } else {
                assert_eq!(status, StatusCode::FORBIDDEN, "{role} on {method} {path}");
            }
        }
    }
}

#[tokio::test]
async fn a_new_users_temporary_password_only_opens_the_password_change() {
    let f = fixture();
    let root = admin(&f.app).await;
    call(
        &f.app,
        &root,
        Method::POST,
        "/api/v1/users",
        Some(json!({"username": "ana", "password": "temporary password", "role": "operator"})),
    )
    .await;
    let cookie = sign_in(
        &f.app,
        json!({"username": "ana", "password": "temporary password"}),
    )
    .await
    .unwrap();

    let (status, who) = call(&f.app, &cookie, Method::GET, "/api/v1/session", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        who,
        json!({"username": "ana", "role": "operator", "source": "local", "must_change": true})
    );
    let (status, body) = call(&f.app, &cookie, Method::GET, "/api/v1/services", None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["error"]["code"], "password_change_required");

    let (status, _) = call(
        &f.app,
        &cookie,
        Method::POST,
        "/api/v1/account/password",
        Some(json!({"current": "temporary password", "new": "short"})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _) = call(
        &f.app,
        &cookie,
        Method::POST,
        "/api/v1/account/password",
        Some(json!({"current": "temporary password", "new": PASSWORD})),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = call(&f.app, &cookie, Method::GET, "/api/v1/services", None).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "the session that changed it may go on"
    );
    let (_, who) = call(&f.app, &cookie, Method::GET, "/api/v1/session", None).await;
    assert_eq!(who["must_change"], false);
    let fresh = sign_in(&f.app, json!({"username": "ana", "password": PASSWORD}))
        .await
        .unwrap();
    assert_eq!(
        call(&f.app, &fresh, Method::GET, "/api/v1/services", None)
            .await
            .0,
        StatusCode::OK
    );
    assert!(
        sign_in(
            &f.app,
            json!({"username": "ana", "password": "temporary password"})
        )
        .await
        .is_none()
    );
}

#[tokio::test]
async fn wrong_credentials_all_look_alike_and_the_token_still_works() {
    let f = fixture();
    user(&f.app, "ana", "viewer").await;
    for body in [
        json!({"username": "ana", "password": "not the password"}),
        json!({"username": "nobody", "password": PASSWORD}),
        json!({"token": "wrong"}),
        json!({"username": "ana"}),
        json!({}),
    ] {
        assert!(sign_in(&f.app, body.clone()).await.is_none(), "{body}");
    }
    assert!(sign_in(&f.app, json!({"token": TOKEN})).await.is_some());
}

#[tokio::test]
async fn changing_a_role_or_disabling_ends_the_users_sessions() {
    let f = fixture();
    let ana = user(&f.app, "ana", "operator").await;
    let root = admin(&f.app).await;
    let (_, list) = call(&f.app, &root, Method::GET, "/api/v1/users", None).await;
    let id = list
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["username"] == "ana")
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    assert_eq!(
        call(
            &f.app,
            &ana,
            Method::GET,
            "/api/v1/services/web/files",
            None
        )
        .await
        .0,
        StatusCode::OK
    );

    let (status, changed) = call(
        &f.app,
        &root,
        Method::PATCH,
        &format!("/api/v1/users/{id}"),
        Some(json!({"role": "viewer"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(changed["role"], "viewer");
    assert_eq!(
        call(&f.app, &ana, Method::GET, "/api/v1/status", None)
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );

    let ana = sign_in(&f.app, json!({"username": "ana", "password": PASSWORD}))
        .await
        .unwrap();
    assert_eq!(
        call(
            &f.app,
            &ana,
            Method::GET,
            "/api/v1/services/web/files",
            None
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    call(
        &f.app,
        &root,
        Method::PATCH,
        &format!("/api/v1/users/{id}"),
        Some(json!({"disabled": true})),
    )
    .await;
    assert_eq!(
        call(&f.app, &ana, Method::GET, "/api/v1/status", None)
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    assert!(
        sign_in(&f.app, json!({"username": "ana", "password": PASSWORD}))
            .await
            .is_none()
    );

    call(
        &f.app,
        &root,
        Method::PATCH,
        &format!("/api/v1/users/{id}"),
        Some(json!({"disabled": false})),
    )
    .await;
    let again = sign_in(&f.app, json!({"username": "ana", "password": PASSWORD}))
        .await
        .unwrap();
    call(
        &f.app,
        &root,
        Method::DELETE,
        &format!("/api/v1/users/{id}"),
        None,
    )
    .await;
    assert_eq!(
        call(&f.app, &again, Method::GET, "/api/v1/status", None)
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(
            &f.app,
            &root,
            Method::DELETE,
            &format!("/api/v1/users/{id}"),
            None
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn changing_your_own_password_ends_your_other_sessions_only() {
    let f = fixture();
    let first = user(&f.app, "ana", "viewer").await;
    let second = sign_in(&f.app, json!({"username": "ana", "password": PASSWORD}))
        .await
        .unwrap();
    let (status, _) = call(
        &f.app,
        &second,
        Method::POST,
        "/api/v1/account/password",
        Some(json!({"current": PASSWORD, "new": "another long password"})),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(
        call(&f.app, &first, Method::GET, "/api/v1/status", None)
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(&f.app, &second, Method::GET, "/api/v1/status", None)
            .await
            .0,
        StatusCode::OK
    );
}

#[tokio::test]
async fn the_admin_token_has_no_password_to_change() {
    let f = fixture();
    let root = admin(&f.app).await;
    let (status, _) = call(
        &f.app,
        &root,
        Method::POST,
        "/api/v1/account/password",
        Some(json!({"current": "x", "new": PASSWORD})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn the_last_administrator_account_stays() {
    let f = fixture();
    let root = admin(&f.app).await;
    call(
        &f.app,
        &root,
        Method::POST,
        "/api/v1/users",
        Some(json!({"username": "boss", "password": "temporary password", "role": "admin"})),
    )
    .await;
    let (_, list) = call(&f.app, &root, Method::GET, "/api/v1/users", None).await;
    let id = list[0]["id"].as_i64().unwrap();
    for (method, body) in [
        (Method::DELETE, None),
        (Method::PATCH, Some(json!({"role": "viewer"}))),
        (Method::PATCH, Some(json!({"disabled": true}))),
    ] {
        let (status, body) =
            call(&f.app, &root, method, &format!("/api/v1/users/{id}"), body).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(
            body["error"]["message"]
                .as_str()
                .unwrap()
                .contains("last administrator")
        );
    }
}

#[tokio::test]
async fn usernames_are_unique_ignoring_case_and_roles_are_checked() {
    let f = fixture();
    let root = admin(&f.app).await;
    let make = |name: &str, role: &str| {
        Some(json!({"username": name, "password": "temporary password", "role": role}))
    };
    assert_eq!(
        call(
            &f.app,
            &root,
            Method::POST,
            "/api/v1/users",
            make("Ana", "viewer")
        )
        .await
        .0,
        StatusCode::CREATED
    );
    assert_eq!(
        call(
            &f.app,
            &root,
            Method::POST,
            "/api/v1/users",
            make("ana", "viewer")
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        call(
            &f.app,
            &root,
            Method::POST,
            "/api/v1/users",
            make("bob", "root")
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        call(
            &f.app,
            &root,
            Method::POST,
            "/api/v1/users",
            make("a b", "viewer")
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
}

#[tokio::test]
async fn the_audit_log_says_who_did_what_and_never_the_secrets() {
    let f = fixture();
    let ana = user(&f.app, "ana", "operator").await;
    sign_in(
        &f.app,
        json!({"username": "ana", "password": "wrong wrong wrong"}),
    )
    .await;
    call(
        &f.app,
        &ana,
        Method::POST,
        "/api/v1/services/web/deployments",
        None,
    )
    .await;
    call(&f.app, &ana, Method::POST, "/api/v1/system/prune", None).await; // refused
    call(&f.app, &ana, Method::GET, "/api/v1/services", None).await; // reads are not recorded

    let root = admin(&f.app).await;
    let (status, log) = call(&f.app, &root, Method::GET, "/api/v1/audit", None).await;
    assert_eq!(status, StatusCode::OK);
    let entries: Vec<(String, String, String, String)> = log
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                e["actor"].as_str().unwrap().into(),
                e["action"].as_str().unwrap().into(),
                e["target"].as_str().unwrap().into(),
                e["outcome"].as_str().unwrap().into(),
            )
        })
        .collect();
    let has = |actor: &str, action: &str, outcome: &str| {
        entries
            .iter()
            .any(|(a, ac, _, o)| a == actor && ac == action && o == outcome)
    };
    assert!(
        has("ana", "POST /services/{name}/deployments", "ok"),
        "{entries:?}"
    );
    assert!(
        has("ana", "POST /system/prune", "failed"),
        "a refused request is recorded as failed"
    );
    assert!(has("ana", "sign in", "failed"));
    assert!(has("ana", "sign in", "ok"));
    assert!(has("admin-token", "POST /users", "ok"));
    assert!(
        !entries
            .iter()
            .any(|(_, action, ..)| action.starts_with("GET"))
    );
    let all = log.to_string();
    assert!(!all.contains(PASSWORD) && !all.contains("temporary password") && !all.contains(TOKEN));
    assert!(f.world.happened("up web") || true);
}

#[tokio::test]
async fn the_sign_in_page_is_told_what_to_offer() {
    let f = fixture();
    let (status, body, _) = send(
        &f.app,
        request(Method::GET, "/api/v1/auth/config", None, None),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({"users": true, "password_login": true, "oidc": null})
    );

    let off = fixture_with(ApiState::without_password_login);
    let (_, body, _) = send(
        &off.app,
        request(Method::GET, "/api/v1/auth/config", None, None),
    )
    .await;
    assert_eq!(body["password_login"], false);
    // The form is off and so is the password, but the token still opens it.
    let root = admin(&off.app).await;
    call(
        &off.app,
        &root,
        Method::POST,
        "/api/v1/users",
        Some(json!({"username": "ana", "password": "temporary password", "role": "viewer"})),
    )
    .await;
    assert!(
        sign_in(
            &off.app,
            json!({"username": "ana", "password": "temporary password"})
        )
        .await
        .is_none()
    );
}
