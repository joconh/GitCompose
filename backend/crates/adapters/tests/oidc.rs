//! OpenID Connect sign-in against a provider played by the test.
#[path = "../../application/tests/support/mod.rs"]
mod support;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::rsa::{KeyPair as RsaKeyPair, KeySize, PublicKeyComponents};
use aws_lc_rs::signature::{
    ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair as _, RSA_PKCS1_SHA256,
};
use axum::body::{Body, to_bytes};
use axum::extract::{Form, State};
use axum::http::{HeaderMap, Method, Request, StatusCode, header};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use git_compose_adapters::http::oidc::{OidcConfig, role_for, verify_token};
use git_compose_adapters::http::{ApiState, AuthConfig, router};
use git_compose_adapters::password::Argon2Hasher;
use git_compose_adapters::store::SqliteStore;
use git_compose_application::ports::Clock;
use git_compose_application::{Audit, Users};
use git_compose_domain::user::Role;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use support::*;
use tower::ServiceExt;

const CLIENT: &str = "git-compose";
const SECRET: &str = "client-secret";
const NOW: u64 = 1_800_000_000;

enum Signer {
    Es(EcdsaKeyPair),
    Rs(RsaKeyPair),
}

struct Keys {
    signer: Signer,
    kid: &'static str,
}

impl Keys {
    fn es256() -> Self {
        let rng = SystemRandom::new();
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
        let pair =
            EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8.as_ref()).unwrap();
        Self {
            signer: Signer::Es(pair),
            kid: "es-1",
        }
    }

    fn rs256() -> Self {
        let pair = RsaKeyPair::generate(KeySize::Rsa2048).unwrap();
        Self {
            signer: Signer::Rs(pair),
            kid: "rs-1",
        }
    }

    fn jwk(&self) -> Value {
        match &self.signer {
            Signer::Es(pair) => {
                let point = pair.public_key().as_ref();
                json!({"kty": "EC", "crv": "P-256", "kid": self.kid, "use": "sig", "alg": "ES256",
                    "x": B64.encode(&point[1..33]), "y": B64.encode(&point[33..65])})
            }
            Signer::Rs(pair) => {
                let parts: PublicKeyComponents<Vec<u8>> = pair.public_key().into();
                json!({"kty": "RSA", "kid": self.kid, "use": "sig", "alg": "RS256",
                    "n": B64.encode(&parts.n), "e": B64.encode(&parts.e)})
            }
        }
    }

    fn token(&self, claims: &Value) -> String {
        let alg = match self.signer {
            Signer::Es(_) => "ES256",
            Signer::Rs(_) => "RS256",
        };
        let header = B64.encode(json!({"alg": alg, "kid": self.kid, "typ": "JWT"}).to_string());
        let payload = B64.encode(claims.to_string());
        let signed = format!("{header}.{payload}");
        let rng = SystemRandom::new();
        let signature = match &self.signer {
            Signer::Es(pair) => pair
                .sign(&rng, signed.as_bytes())
                .unwrap()
                .as_ref()
                .to_vec(),
            Signer::Rs(pair) => {
                let mut out = vec![0u8; pair.public_modulus_len()];
                pair.sign(&RSA_PKCS1_SHA256, &rng, signed.as_bytes(), &mut out)
                    .unwrap();
                out
            }
        };
        format!("{signed}.{}", B64.encode(signature))
    }
}

fn claims(issuer: &str, nonce: &str) -> Value {
    json!({"iss": issuer, "aud": CLIENT, "sub": "user-1", "exp": NOW + 600, "nonce": nonce,
        "email": "ana@example.com", "preferred_username": "ana", "groups": ["ops"]})
}

#[test]
fn accepts_a_good_token_signed_with_either_algorithm() {
    for keys in [Keys::es256(), Keys::rs256()] {
        let token = keys.token(&claims("https://idp", "n1"));
        let got = verify_token(&token, &[keys.jwk()], "https://idp", CLIENT, "n1", NOW).unwrap();
        assert_eq!(got["sub"], "user-1");
    }
}

#[test]
fn refuses_what_is_not_right_about_a_token() {
    let keys = Keys::es256();
    let other = Keys::es256();
    let jwks = [keys.jwk()];
    let check =
        |token: &str, now: u64| verify_token(token, &jwks, "https://idp", CLIENT, "n1", now);
    let good = claims("https://idp", "n1");
    assert!(check(&keys.token(&good), NOW).is_ok());

    let with = |key: &str, value: Value| {
        let mut c = good.clone();
        c[key] = value;
        keys.token(&c)
    };
    assert!(
        check(&other.token(&good), NOW)
            .unwrap_err()
            .contains("signature"),
        "another key's signature"
    );
    assert!(
        check(&with("iss", json!("https://evil")), NOW)
            .unwrap_err()
            .contains("issuer")
    );
    assert!(
        check(&with("aud", json!("someone-else")), NOW)
            .unwrap_err()
            .contains("another application")
    );
    assert!(
        check(&with("aud", json!([CLIENT, "x"])), NOW)
            .unwrap_err()
            .contains("another party")
    );
    assert!(check(&with("aud", json!([CLIENT, "x"]).clone()), NOW).is_err());
    assert!(
        check(&with("nonce", json!("n2")), NOW)
            .unwrap_err()
            .contains("sign-in")
    );
    assert!(
        check(&keys.token(&good), NOW + 601 + 60)
            .unwrap_err()
            .contains("expired")
    );
    assert!(
        check(&with("exp", json!(null)), NOW)
            .unwrap_err()
            .contains("expired")
    );
    assert!(check("a.b", NOW).is_err());
    assert!(check("not a token", NOW).is_err());
}

#[test]
fn an_audience_list_is_fine_when_the_party_is_us() {
    let keys = Keys::es256();
    let mut c = claims("https://idp", "n1");
    c["aud"] = json!([CLIENT, "other"]);
    c["azp"] = json!(CLIENT);
    assert!(
        verify_token(
            &keys.token(&c),
            &[keys.jwk()],
            "https://idp",
            CLIENT,
            "n1",
            NOW
        )
        .is_ok()
    );
}

#[test]
fn never_accepts_an_unsigned_token_or_a_shared_secret_algorithm() {
    let keys = Keys::es256();
    let payload = B64.encode(claims("https://idp", "n1").to_string());
    for alg in ["none", "HS256"] {
        let header = B64.encode(json!({"alg": alg, "kid": keys.kid}).to_string());
        let token = format!("{header}.{payload}.{}", B64.encode("anything"));
        assert!(
            verify_token(&token, &[keys.jwk()], "https://idp", CLIENT, "n1", NOW).is_err(),
            "{alg}"
        );
    }
    // An EC key does not verify an RS256 header and the reverse.
    let rs = Keys::rs256();
    let token = rs.token(&claims("https://idp", "n1"));
    assert!(verify_token(&token, &[keys.jwk()], "https://idp", CLIENT, "n1", NOW).is_err());
}

fn config(issuer: &str) -> OidcConfig {
    OidcConfig {
        issuer: issuer.into(),
        client_id: CLIENT.into(),
        client_secret: SECRET.into(),
        redirect_url: "http://app.example/api/v1/oidc/callback".into(),
        scopes: "openid email profile groups".into(),
        groups_claim: "groups".into(),
        admin_group: Some("admins".into()),
        operator_group: Some("ops".into()),
        viewer_group: Some("everyone".into()),
        default_role: None,
        name: "Acme SSO".into(),
    }
}

#[test]
fn the_highest_matching_group_wins_and_none_means_the_default() {
    let mut c = config("https://idp");
    let groups = |g: &[&str]| g.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(
        role_for(&c, &groups(&["everyone", "ops"])),
        Some(Role::Operator)
    );
    assert_eq!(
        role_for(&c, &groups(&["everyone", "ops", "admins"])),
        Some(Role::Admin)
    );
    assert_eq!(role_for(&c, &groups(&["everyone"])), Some(Role::Viewer));
    assert_eq!(role_for(&c, &groups(&["strangers"])), None);
    c.default_role = Some(Role::Viewer);
    assert_eq!(role_for(&c, &groups(&["strangers"])), Some(Role::Viewer));
    c.admin_group = None;
    assert_eq!(
        role_for(&c, &groups(&["admins"])),
        Some(Role::Viewer),
        "an unset group matches nobody"
    );
}

/// The provider: what it will say, and what it was asked.
struct Idp {
    keys: Keys,
    issuer: String,
    groups: Mutex<Value>,
    in_userinfo: Mutex<bool>,
    nonce: Mutex<String>,
    challenge: Mutex<String>,
    last_token_request: Mutex<HashMap<String, String>>,
    last_auth_header: Mutex<String>,
}

async fn discovery(State(idp): State<Arc<Idp>>) -> Json<Value> {
    Json(json!({
        "issuer": idp.issuer,
        "authorization_endpoint": format!("{}/authorize", idp.issuer),
        "token_endpoint": format!("{}/token", idp.issuer),
        "jwks_uri": format!("{}/jwks", idp.issuer),
        "userinfo_endpoint": format!("{}/userinfo", idp.issuer),
    }))
}

async fn jwks(State(idp): State<Arc<Idp>>) -> Json<Value> {
    Json(json!({"keys": [idp.keys.jwk()]}))
}

async fn token(
    State(idp): State<Arc<Idp>>,
    headers: HeaderMap,
    Form(form): Form<HashMap<String, String>>,
) -> (StatusCode, Json<Value>) {
    *idp.last_auth_header.lock().unwrap() = headers
        .get(header::AUTHORIZATION)
        .and_then(|h| h.to_str().ok())
        .unwrap_or_default()
        .to_string();
    *idp.last_token_request.lock().unwrap() = form.clone();
    // PKCE: the verifier must hash to the challenge sent at the start.
    let verifier = form.get("code_verifier").cloned().unwrap_or_default();
    let expected = B64.encode(Sha256::digest(verifier.as_bytes()));
    if form.get("code").map(String::as_str) != Some("good-code")
        || expected != *idp.challenge.lock().unwrap()
    {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "invalid_grant"})),
        );
    }
    let mut c = claims(&idp.issuer, &idp.nonce.lock().unwrap());
    if *idp.in_userinfo.lock().unwrap() {
        c.as_object_mut().unwrap().remove("groups");
    } else {
        c["groups"] = idp.groups.lock().unwrap().clone();
    }
    c["exp"] = json!(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
            + 600
    );
    (
        StatusCode::OK,
        Json(json!({"id_token": idp.keys.token(&c), "access_token": "at", "token_type": "Bearer"})),
    )
}

async fn userinfo(State(idp): State<Arc<Idp>>, headers: HeaderMap) -> Json<Value> {
    assert_eq!(headers[header::AUTHORIZATION], "Bearer at");
    Json(json!({"sub": "user-1", "groups": idp.groups.lock().unwrap().clone()}))
}

async fn start_idp() -> Arc<Idp> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let issuer = format!("http://{}", listener.local_addr().unwrap());
    let idp = Arc::new(Idp {
        keys: Keys::es256(),
        issuer,
        groups: Mutex::new(json!(["ops"])),
        in_userinfo: Mutex::new(false),
        nonce: Mutex::default(),
        challenge: Mutex::default(),
        last_token_request: Mutex::default(),
        last_auth_header: Mutex::default(),
    });
    let app = Router::new()
        .route("/.well-known/openid-configuration", get(discovery))
        .route("/jwks", get(jwks))
        .route("/token", post(token))
        .route("/userinfo", get(userinfo))
        .with_state(idp.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    idp
}

struct App {
    router: Router,
    _dir: tempfile::TempDir,
}

fn app(idp: &Idp, configure: impl FnOnce(OidcConfig) -> OidcConfig) -> App {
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
            admin_token: "s3cr3t-token".into(),
            secure_cookie: false,
            failure_delay: Duration::ZERO,
            session_ttl: Duration::from_secs(3600),
        },
    )
    .with_users(users, Arc::new(Audit::new(store, clock)))
    .with_oidc(configure(config(&idp.issuer)));
    App {
        router: router(state),
        _dir: dir,
    }
}

async fn get_path(
    app: &Router,
    path: &str,
    cookie: Option<&str>,
) -> (StatusCode, HeaderMap, Value) {
    let mut builder = Request::builder().method(Method::GET).uri(path);
    if let Some(cookie) = cookie {
        builder = builder.header(header::COOKIE, cookie);
    }
    let response = app
        .clone()
        .oneshot(builder.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let (status, headers) = (response.status(), response.headers().clone());
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (
        status,
        headers,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

fn cookies(headers: &HeaderMap) -> Vec<String> {
    headers
        .get_all(header::SET_COOKIE)
        .iter()
        .map(|c| c.to_str().unwrap().to_string())
        .collect()
}

fn pair(cookie: &str) -> String {
    cookie.split(';').next().unwrap().to_string()
}

/// Starts a sign-in and tells the provider what the browser will have sent.
async fn start(app: &Router, idp: &Idp) -> (String, String) {
    let (status, headers, _) = get_path(app, "/api/v1/oidc/login", None).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    let location = url::Url::parse(headers[header::LOCATION].to_str().unwrap()).unwrap();
    assert_eq!(location.path(), "/authorize");
    let q: HashMap<_, _> = location.query_pairs().into_owned().collect();
    assert_eq!(q["response_type"], "code");
    assert_eq!(q["client_id"], CLIENT);
    assert_eq!(q["code_challenge_method"], "S256");
    assert_eq!(q["redirect_uri"], "http://app.example/api/v1/oidc/callback");
    assert!(q["scope"].contains("openid"));
    *idp.nonce.lock().unwrap() = q["nonce"].clone();
    *idp.challenge.lock().unwrap() = q["code_challenge"].clone();
    let state_cookie = cookies(&headers)
        .into_iter()
        .find(|c| c.starts_with("gc_oidc="))
        .unwrap();
    assert!(state_cookie.contains("SameSite=Lax") && state_cookie.contains("HttpOnly"));
    assert!(state_cookie.contains("Path=/api/v1/oidc"));
    (q["state"].clone(), pair(&state_cookie))
}

fn landed_ok(headers: &HeaderMap) -> bool {
    headers[header::LOCATION] == "/"
}

#[tokio::test]
async fn a_person_signs_in_through_the_provider_and_gets_the_role_of_their_group() {
    let idp = start_idp().await;
    let app = app(&idp, |c| c);
    let (_, _, config) = get_path(&app.router, "/api/v1/auth/config", None).await;
    assert_eq!(config["oidc"], json!({"name": "Acme SSO"}));

    let (state, state_cookie) = start(&app.router, &idp).await;
    let (status, headers, _) = get_path(
        &app.router,
        &format!("/api/v1/oidc/callback?code=good-code&state={state}"),
        Some(&state_cookie),
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert!(landed_ok(&headers), "{:?}", headers[header::LOCATION]);
    let session = cookies(&headers)
        .into_iter()
        .find(|c| c.starts_with("gc_session="))
        .unwrap();
    assert!(session.contains("SameSite=Strict") && session.contains("HttpOnly"));
    assert!(
        cookies(&headers)
            .iter()
            .any(|c| c.starts_with("gc_oidc=;") && c.contains("Max-Age=0")),
        "the state cookie is cleared"
    );

    let (status, _, who) = get_path(&app.router, "/api/v1/session", Some(&pair(&session))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        who,
        json!({"username": "ana", "role": "operator", "source": "oidc", "must_change": false})
    );
    // The role is enforced: an operator, not an administrator.
    assert_eq!(
        get_path(
            &app.router,
            "/api/v1/services/web/files",
            Some(&pair(&session))
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        get_path(&app.router, "/api/v1/users", Some(&pair(&session)))
            .await
            .0,
        StatusCode::FORBIDDEN
    );

    // The provider got the code, the verifier and the client's credentials.
    let sent = idp.last_token_request.lock().unwrap().clone();
    assert_eq!(sent["grant_type"], "authorization_code");
    assert_eq!(
        sent["redirect_uri"],
        "http://app.example/api/v1/oidc/callback"
    );
    assert!(idp.last_auth_header.lock().unwrap().starts_with("Basic "));
}

#[tokio::test]
async fn the_role_follows_the_groups_at_the_next_sign_in() {
    let idp = start_idp().await;
    let app = app(&idp, |c| c);
    for (groups, role) in [
        (json!(["everyone"]), "viewer"),
        (json!(["ops"]), "operator"),
        (json!(["admins"]), "admin"),
    ] {
        *idp.groups.lock().unwrap() = groups;
        let (state, cookie) = start(&app.router, &idp).await;
        let (_, headers, _) = get_path(
            &app.router,
            &format!("/api/v1/oidc/callback?code=good-code&state={state}"),
            Some(&cookie),
        )
        .await;
        let session = cookies(&headers)
            .into_iter()
            .find(|c| c.starts_with("gc_session="))
            .unwrap_or_else(|| panic!("{role}: {:?}", headers[header::LOCATION]));
        let (_, _, who) = get_path(&app.router, "/api/v1/session", Some(&pair(&session))).await;
        assert_eq!(who["role"], role);
    }
}

#[tokio::test]
async fn groups_kept_out_of_the_id_token_are_read_from_userinfo() {
    let idp = start_idp().await;
    *idp.in_userinfo.lock().unwrap() = true;
    *idp.groups.lock().unwrap() = json!(["admins"]);
    let app = app(&idp, |c| c);
    let (state, cookie) = start(&app.router, &idp).await;
    let (_, headers, _) = get_path(
        &app.router,
        &format!("/api/v1/oidc/callback?code=good-code&state={state}"),
        Some(&cookie),
    )
    .await;
    let session = cookies(&headers)
        .into_iter()
        .find(|c| c.starts_with("gc_session="))
        .unwrap();
    let (_, _, who) = get_path(&app.router, "/api/v1/session", Some(&pair(&session))).await;
    assert_eq!(who["role"], "admin");
}

#[tokio::test]
async fn no_matching_group_means_no_session_and_a_clear_message() {
    let idp = start_idp().await;
    *idp.groups.lock().unwrap() = json!(["strangers"]);
    let app = app(&idp, |c| c);
    let (state, cookie) = start(&app.router, &idp).await;
    let (_, headers, _) = get_path(
        &app.router,
        &format!("/api/v1/oidc/callback?code=good-code&state={state}"),
        Some(&cookie),
    )
    .await;
    let location = headers[header::LOCATION].to_str().unwrap();
    assert!(location.starts_with("/?login_error="), "{location}");
    assert!(
        location.contains("None+of+your+groups") || location.contains("None%20of%20your%20groups"),
        "{location}"
    );
    assert!(
        !cookies(&headers)
            .iter()
            .any(|c| c.starts_with("gc_session="))
    );

    // With a default role, the same person is let in.
    let open = self::app(&idp, |mut c| {
        c.default_role = Some(Role::Viewer);
        c
    });
    let (state, cookie) = start(&open.router, &idp).await;
    let (_, headers, _) = get_path(
        &open.router,
        &format!("/api/v1/oidc/callback?code=good-code&state={state}"),
        Some(&cookie),
    )
    .await;
    assert!(landed_ok(&headers));
}

#[tokio::test]
async fn a_callback_that_does_not_belong_to_this_browser_signs_nobody_in() {
    let idp = start_idp().await;
    let app = app(&idp, |c| c);
    let (state, cookie) = start(&app.router, &idp).await;
    let path = format!("/api/v1/oidc/callback?code=good-code&state={state}");
    let signed_in = |h: &HeaderMap| cookies(h).iter().any(|c| c.starts_with("gc_session="));

    // No cookie: a sign-in someone else started in this victim's browser.
    let (_, headers, _) = get_path(&app.router, &path, None).await;
    assert!(!signed_in(&headers) && !landed_ok(&headers));
    // A cookie for another state.
    let (_, headers, _) = get_path(&app.router, &path, Some("gc_oidc=other")).await;
    assert!(!signed_in(&headers));
    // A state nobody started.
    let (_, headers, _) = get_path(
        &app.router,
        "/api/v1/oidc/callback?code=good-code&state=made-up",
        Some("gc_oidc=made-up"),
    )
    .await;
    assert!(!signed_in(&headers));
    // A wrong code.
    let (state2, cookie2) = start(&app.router, &idp).await;
    let (_, headers, _) = get_path(
        &app.router,
        &format!("/api/v1/oidc/callback?code=bad&state={state2}"),
        Some(&cookie2),
    )
    .await;
    assert!(!signed_in(&headers));
    // The provider reporting an error.
    let (_, headers, _) = get_path(
        &app.router,
        "/api/v1/oidc/callback?error=access_denied",
        Some(&cookie),
    )
    .await;
    assert!(!signed_in(&headers));
    // And a real one works once, then cannot be replayed.
    let (state, cookie) = start(&app.router, &idp).await;
    let path = format!("/api/v1/oidc/callback?code=good-code&state={state}");
    let (_, headers, _) = get_path(&app.router, &path, Some(&cookie)).await;
    assert!(signed_in(&headers));
    let (_, headers, _) = get_path(&app.router, &path, Some(&cookie)).await;
    assert!(!signed_in(&headers), "a state can be used once");
}

#[tokio::test]
async fn a_token_for_another_sign_in_is_refused() {
    let idp = start_idp().await;
    let app = app(&idp, |c| c);
    let (state, cookie) = start(&app.router, &idp).await;
    // The provider answers with a token carrying another nonce.
    *idp.nonce.lock().unwrap() = "somebody-elses".into();
    let (_, headers, _) = get_path(
        &app.router,
        &format!("/api/v1/oidc/callback?code=good-code&state={state}"),
        Some(&cookie),
    )
    .await;
    assert!(
        !cookies(&headers)
            .iter()
            .any(|c| c.starts_with("gc_session="))
    );
}

#[tokio::test]
async fn a_provider_that_cannot_be_reached_is_reported_not_crashed() {
    let idp = start_idp().await;
    let app = app(&idp, |mut c| {
        c.issuer = "http://127.0.0.1:1".into();
        c
    });
    let (status, headers, _) = get_path(&app.router, "/api/v1/oidc/login", None).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert!(
        headers[header::LOCATION]
            .to_str()
            .unwrap()
            .starts_with("/?login_error=")
    );
}

#[tokio::test]
async fn without_oidc_the_routes_do_not_exist() {
    let world = World::default();
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(SqliteStore::open(&dir.path().join("state.db"), 50).unwrap());
    let clock: Arc<dyn Clock> = world.arc();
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
            admin_token: "s3cr3t-token".into(),
            secure_cookie: false,
            failure_delay: Duration::ZERO,
            session_ttl: Duration::from_secs(60),
        },
    )
    .with_users(
        Arc::new(Users::new(
            store.clone(),
            Arc::new(Argon2Hasher),
            clock.clone(),
        )),
        Arc::new(Audit::new(store, clock)),
    );
    let router = router(state);
    assert_eq!(
        get_path(&router, "/api/v1/oidc/login", None).await.0,
        StatusCode::NOT_FOUND
    );
    let (_, _, config) = get_path(&router, "/api/v1/auth/config", None).await;
    assert_eq!(config["oidc"], Value::Null);
}
