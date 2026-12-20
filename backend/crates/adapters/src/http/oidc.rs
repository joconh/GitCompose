//! Signing in through an OpenID Connect provider (authorization code with PKCE).
//!
//! The ID token's signature is checked against the provider's published keys
//! (RS256 and ES256 only), then its issuer, audience, expiry and nonce.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use aws_lc_rs::signature::{
    ECDSA_P256_SHA256_FIXED, RSA_PKCS1_2048_8192_SHA256, UnparsedPublicKey,
};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use git_compose_domain::user::Role;
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::auth::Identity;

/// How long a started sign-in may take.
const PENDING_FOR: Duration = Duration::from_secs(600);
/// Sign-ins that have started and not come back; the oldest are dropped.
const MAX_PENDING: usize = 200;
/// How long the provider's keys and endpoints are trusted before being read again.
const KEYS_FOR: Duration = Duration::from_secs(3600);
/// Allowed clock difference with the provider.
const LEEWAY: u64 = 60;
const TIMEOUT: Duration = Duration::from_secs(10);

pub struct OidcConfig {
    pub issuer: String,
    pub client_id: String,
    pub client_secret: String,
    /// `PUBLIC_URL/api/v1/oidc/callback`.
    pub redirect_url: String,
    pub scopes: String,
    pub groups_claim: String,
    pub admin_group: Option<String>,
    pub operator_group: Option<String>,
    pub viewer_group: Option<String>,
    /// For a person none of the groups matches; none means no access.
    pub default_role: Option<Role>,
    /// Shown on the button.
    pub name: String,
}

#[derive(Clone, Deserialize)]
struct Discovery {
    issuer: String,
    authorization_endpoint: String,
    token_endpoint: String,
    jwks_uri: String,
    userinfo_endpoint: Option<String>,
}

struct Pending {
    nonce: String,
    verifier: String,
    started: Instant,
}

/// Who the provider says signed in.
#[derive(Debug, PartialEq, Eq)]
pub struct Claims {
    pub subject: String,
    pub name_hint: String,
    pub email: Option<String>,
    pub role: Option<Role>,
}

pub struct Oidc {
    config: OidcConfig,
    http: reqwest::Client,
    discovery: Mutex<Option<(Instant, Discovery)>>,
    keys: Mutex<Option<(Instant, Vec<Value>)>>,
    pending: Mutex<HashMap<String, Pending>>,
}

fn random(bytes: usize) -> Result<String, String> {
    let mut buffer = vec![0u8; bytes];
    getrandom::fill(&mut buffer).map_err(|_| "no randomness".to_string())?;
    Ok(B64.encode(buffer))
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// The provider must be reached over HTTPS, except on this machine.
pub fn check_issuer(issuer: &str) -> Result<(), String> {
    let local = ["http://localhost", "http://127.0.0.1", "http://[::1]"]
        .iter()
        .any(|prefix| issuer.starts_with(prefix));
    if issuer.starts_with("https://") || local {
        Ok(())
    } else {
        Err("OIDC_ISSUER must start with https://".into())
    }
}

impl Oidc {
    pub fn new(config: OidcConfig) -> Self {
        Self {
            config,
            http: reqwest::Client::builder()
                .timeout(TIMEOUT)
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .unwrap_or_default(),
            discovery: Mutex::default(),
            keys: Mutex::default(),
            pending: Mutex::default(),
        }
    }

    pub fn name(&self) -> &str {
        &self.config.name
    }

    async fn discover(&self) -> Result<Discovery, String> {
        if let Some((at, found)) = &*self.discovery.lock().expect("oidc poisoned")
            && at.elapsed() < KEYS_FOR
        {
            return Ok(found.clone());
        }
        let url = format!(
            "{}/.well-known/openid-configuration",
            self.config.issuer.trim_end_matches('/')
        );
        let found: Discovery = self
            .http
            .get(url)
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(|e| {
                format!(
                    "could not read the provider's configuration: {}",
                    e.without_url()
                )
            })?
            .json()
            .await
            .map_err(|e| {
                format!(
                    "the provider's configuration is not valid: {}",
                    e.without_url()
                )
            })?;
        if found.issuer.trim_end_matches('/') != self.config.issuer.trim_end_matches('/') {
            return Err("the provider's issuer is not the one configured".into());
        }
        *self.discovery.lock().expect("oidc poisoned") = Some((Instant::now(), found.clone()));
        Ok(found)
    }

    /// Where to send the browser, and the state to remember in a cookie.
    pub async fn start(&self) -> Result<(String, String), String> {
        let discovery = self.discover().await?;
        let state = random(32)?;
        let nonce = random(32)?;
        let verifier = random(32)?;
        let challenge = B64.encode(Sha256::digest(verifier.as_bytes()));
        {
            let mut pending = self.pending.lock().expect("oidc poisoned");
            pending.retain(|_, p| p.started.elapsed() < PENDING_FOR);
            while pending.len() >= MAX_PENDING {
                let oldest = pending
                    .iter()
                    .min_by_key(|(_, p)| p.started)
                    .map(|(k, _)| k.clone());
                match oldest {
                    Some(key) => pending.remove(&key),
                    None => break,
                };
            }
            pending.insert(
                state.clone(),
                Pending {
                    nonce: nonce.clone(),
                    verifier,
                    started: Instant::now(),
                },
            );
        }
        let mut url = url::Url::parse(&discovery.authorization_endpoint)
            .map_err(|_| "the provider's authorization endpoint is not valid".to_string())?;
        url.query_pairs_mut()
            .append_pair("response_type", "code")
            .append_pair("client_id", &self.config.client_id)
            .append_pair("redirect_uri", &self.config.redirect_url)
            .append_pair("scope", &self.config.scopes)
            .append_pair("state", &state)
            .append_pair("nonce", &nonce)
            .append_pair("code_challenge", &challenge)
            .append_pair("code_challenge_method", "S256");
        Ok((url.into(), state))
    }

    /// Finishes a sign-in: `state` came back in the URL and in the browser's cookie.
    pub async fn finish(&self, code: &str, state: &str) -> Result<Claims, String> {
        let pending = self
            .pending
            .lock()
            .expect("oidc poisoned")
            .remove(state)
            .filter(|p| p.started.elapsed() < PENDING_FOR)
            .ok_or("this sign-in expired or was not started here")?;
        let discovery = self.discover().await?;
        let response: Value = self
            .http
            .post(&discovery.token_endpoint)
            .basic_auth(
                url::form_urlencoded::byte_serialize(self.config.client_id.as_bytes())
                    .collect::<String>(),
                Some(
                    url::form_urlencoded::byte_serialize(self.config.client_secret.as_bytes())
                        .collect::<String>(),
                ),
            )
            .form(&[
                ("grant_type", "authorization_code"),
                ("code", code),
                ("redirect_uri", self.config.redirect_url.as_str()),
                ("code_verifier", pending.verifier.as_str()),
            ])
            .send()
            .await
            .map_err(|e| format!("could not reach the provider: {}", e.without_url()))?
            .json()
            .await
            .map_err(|e| format!("the provider's answer is not valid: {}", e.without_url()))?;
        let Some(id_token) = response["id_token"].as_str() else {
            let reason = response["error"].as_str().unwrap_or("no ID token");
            return Err(format!("the provider refused the sign-in: {reason}"));
        };
        let claims = self.verify(id_token, &discovery, &pending.nonce).await?;
        let mut groups = groups_of(&claims, &self.config.groups_claim);
        // Many providers keep groups out of the ID token.
        if groups.is_none()
            && let (Some(endpoint), Some(access)) = (
                &discovery.userinfo_endpoint,
                response["access_token"].as_str(),
            )
        {
            let info: Option<Value> = async {
                self.http
                    .get(endpoint)
                    .bearer_auth(access)
                    .send()
                    .await
                    .ok()?
                    .json()
                    .await
                    .ok()
            }
            .await;
            groups = info.and_then(|i| groups_of(&i, &self.config.groups_claim));
        }
        let email = claims["email"].as_str().map(str::to_string);
        let subject = claims["sub"]
            .as_str()
            .ok_or("the ID token has no subject")?;
        let hint = claims["preferred_username"]
            .as_str()
            .or(email.as_deref())
            .unwrap_or(subject);
        Ok(Claims {
            subject: subject.to_string(),
            name_hint: hint.to_string(),
            email,
            role: role_for(&self.config, &groups.unwrap_or_default()),
        })
    }

    async fn keys(&self, discovery: &Discovery, refresh: bool) -> Result<Vec<Value>, String> {
        if !refresh
            && let Some((at, keys)) = &*self.keys.lock().expect("oidc poisoned")
            && at.elapsed() < KEYS_FOR
        {
            return Ok(keys.clone());
        }
        let document: Value = self
            .http
            .get(&discovery.jwks_uri)
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(|e| format!("could not read the provider's keys: {}", e.without_url()))?
            .json()
            .await
            .map_err(|e| format!("the provider's keys are not valid: {}", e.without_url()))?;
        let keys = document["keys"].as_array().cloned().unwrap_or_default();
        *self.keys.lock().expect("oidc poisoned") = Some((Instant::now(), keys.clone()));
        Ok(keys)
    }

    async fn verify(
        &self,
        token: &str,
        discovery: &Discovery,
        nonce: &str,
    ) -> Result<Value, String> {
        let kid = header_of(token)?.kid;
        let mut keys = self.keys(discovery, false).await?;
        // A key the cache does not know: the provider may have rotated.
        if !keys.iter().any(|k| k["kid"].as_str() == kid.as_deref()) {
            keys = self.keys(discovery, true).await?;
        }
        verify_token(
            token,
            &keys,
            &discovery.issuer,
            &self.config.client_id,
            nonce,
            now(),
        )
    }
}

fn groups_of(claims: &Value, claim: &str) -> Option<Vec<String>> {
    match &claims[claim] {
        Value::Array(items) => Some(
            items
                .iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect(),
        ),
        Value::String(one) => Some(vec![one.clone()]),
        _ => None,
    }
}

/// The highest role any of the groups gives, else the default.
pub fn role_for(config: &OidcConfig, groups: &[String]) -> Option<Role> {
    let has = |group: &Option<String>| group.as_ref().is_some_and(|g| groups.contains(g));
    if has(&config.admin_group) {
        Some(Role::Admin)
    } else if has(&config.operator_group) {
        Some(Role::Operator)
    } else if has(&config.viewer_group) {
        Some(Role::Viewer)
    } else {
        config.default_role
    }
}

struct Header {
    alg: String,
    kid: Option<String>,
}

fn header_of(token: &str) -> Result<Header, String> {
    let first = token.split('.').next().unwrap_or_default();
    let bytes = B64.decode(first).map_err(|_| "the ID token is malformed")?;
    let header: Value = serde_json::from_slice(&bytes).map_err(|_| "the ID token is malformed")?;
    Ok(Header {
        alg: header["alg"].as_str().unwrap_or_default().to_string(),
        kid: header["kid"].as_str().map(str::to_string),
    })
}

/// Checks the signature and the claims and returns the claims.
pub fn verify_token(
    token: &str,
    keys: &[Value],
    issuer: &str,
    client_id: &str,
    nonce: &str,
    now: u64,
) -> Result<Value, String> {
    let parts: Vec<&str> = token.split('.').collect();
    let [header_part, payload_part, signature_part] = parts[..] else {
        return Err("the ID token is malformed".into());
    };
    let header = header_of(token)?;
    let signature = B64
        .decode(signature_part)
        .map_err(|_| "the ID token is malformed")?;
    let signed = format!("{header_part}.{payload_part}");

    // Only the algorithm the key's type allows; never "none" or a shared secret.
    let candidates = keys
        .iter()
        .filter(|k| header.kid.is_none() || k["kid"].as_str() == header.kid.as_deref());
    let mut checked = false;
    for key in candidates {
        let verified = match (header.alg.as_str(), key["kty"].as_str()) {
            ("RS256", Some("RSA")) => rsa_key(key)
                .map(|der| {
                    UnparsedPublicKey::new(&RSA_PKCS1_2048_8192_SHA256, der)
                        .verify(signed.as_bytes(), &signature)
                        .is_ok()
                })
                .unwrap_or(false),
            ("ES256", Some("EC")) if key["crv"] == "P-256" => ec_key(key)
                .map(|point| {
                    UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, point)
                        .verify(signed.as_bytes(), &signature)
                        .is_ok()
                })
                .unwrap_or(false),
            _ => false,
        };
        if verified {
            checked = true;
            break;
        }
    }
    if !checked {
        return Err("the ID token's signature could not be verified".into());
    }

    let payload = B64
        .decode(payload_part)
        .map_err(|_| "the ID token is malformed")?;
    let claims: Value =
        serde_json::from_slice(&payload).map_err(|_| "the ID token is malformed")?;
    if claims["iss"].as_str().map(|i| i.trim_end_matches('/')) != Some(issuer.trim_end_matches('/'))
    {
        return Err("the ID token is from another issuer".into());
    }
    let audiences: Vec<&str> = match &claims["aud"] {
        Value::String(one) => vec![one.as_str()],
        Value::Array(many) => many.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    };
    if !audiences.contains(&client_id) {
        return Err("the ID token is for another application".into());
    }
    if audiences.len() > 1 && claims["azp"].as_str() != Some(client_id) {
        return Err("the ID token was issued to another party".into());
    }
    match claims["exp"].as_u64() {
        Some(exp) if exp + LEEWAY > now => {}
        _ => return Err("the ID token has expired".into()),
    }
    if claims["nonce"].as_str() != Some(nonce) {
        return Err("the ID token does not belong to this sign-in".into());
    }
    Ok(claims)
}

/// A DER `RSAPublicKey`: SEQUENCE { INTEGER n, INTEGER e }.
fn rsa_key(key: &Value) -> Option<Vec<u8>> {
    let n = B64.decode(key["n"].as_str()?).ok()?;
    let e = B64.decode(key["e"].as_str()?).ok()?;
    let mut body = der_integer(&n);
    body.extend(der_integer(&e));
    let mut der = vec![0x30];
    der.extend(der_length(body.len()));
    der.extend(body);
    Some(der)
}

fn der_integer(bytes: &[u8]) -> Vec<u8> {
    let start = bytes
        .iter()
        .position(|b| *b != 0)
        .unwrap_or(bytes.len() - 1);
    let mut value = bytes[start..].to_vec();
    if value.first().is_some_and(|b| b & 0x80 != 0) {
        value.insert(0, 0);
    }
    let mut out = vec![0x02];
    out.extend(der_length(value.len()));
    out.extend(value);
    out
}

fn der_length(length: usize) -> Vec<u8> {
    if length < 128 {
        vec![u8::try_from(length).unwrap_or(0)]
    } else if length < 256 {
        vec![0x81, u8::try_from(length).unwrap_or(0)]
    } else {
        vec![0x82, (length >> 8) as u8, (length & 0xff) as u8]
    }
}

/// An uncompressed P-256 point: 0x04, x, y.
fn ec_key(key: &Value) -> Option<Vec<u8>> {
    let x = B64.decode(key["x"].as_str()?).ok()?;
    let y = B64.decode(key["y"].as_str()?).ok()?;
    if x.len() != 32 || y.len() != 32 {
        return None;
    }
    let mut point = vec![0x04];
    point.extend(x);
    point.extend(y);
    Some(point)
}

/// The cookie that ties a sign-in to the browser that started it.
pub const STATE_COOKIE: &str = "gc_oidc";

/// Where the browser lands, and a short reason if it failed.
pub fn landing(error: Option<&str>) -> String {
    match error {
        None => "/".to_string(),
        Some(reason) => format!(
            "/?login_error={}",
            url::form_urlencoded::byte_serialize(reason.as_bytes()).collect::<String>()
        ),
    }
}

/// An identity for the claims, once the user exists.
pub fn identity(user: &git_compose_domain::user::User) -> Identity {
    Identity::of(user)
}
