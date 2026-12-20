//! Signing in (the admin token, or a username and password, or OIDC) buys a
//! random session id, kept in an HttpOnly cookie. Browsers send it on
//! WebSocket upgrades too. The session knows who it belongs to and the role
//! that person has; each route group asks for the role it needs.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::Extension;
use axum::Json;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use git_compose_domain::user::{Role, User};
use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;
use utoipa::ToSchema;

use super::ApiState;
use super::error::{ApiError, ErrorBody};

const COOKIE: &str = "gc_session";
/// Browsers are told the same lifetime the server enforces.
pub const SESSION_TTL: Duration = Duration::from_secs(30 * 24 * 3600);

/// Signing in again from a new browser closes the oldest session beyond this.
const MAX_SESSIONS: usize = 500;

/// The name the break-glass admin token signs in as.
pub const TOKEN_USER: &str = "admin-token";

/// Who a session belongs to.
#[derive(Debug, Clone)]
pub struct Identity {
    /// `None` for the admin token, which is not a stored user.
    pub user_id: Option<i64>,
    pub name: String,
    pub role: Role,
    /// `token`, `local` or `oidc`.
    pub source: &'static str,
    /// Only the password change is allowed until it is replaced.
    pub must_change: bool,
}

impl Identity {
    pub fn token() -> Self {
        Self {
            user_id: None,
            name: TOKEN_USER.into(),
            role: Role::Admin,
            source: "token",
            must_change: false,
        }
    }

    pub fn of(user: &User) -> Self {
        Self {
            user_id: Some(user.id),
            name: user.username.clone(),
            role: user.role,
            source: user.source.as_str(),
            must_change: user.must_change,
        }
    }
}

struct Session {
    expires: Instant,
    identity: Identity,
}

/// How often an open stream checks that its session is still valid.
const WATCH_EVERY: Duration = Duration::from_secs(1);

pub struct AuthConfig {
    pub admin_token: String,
    /// Set when served over HTTPS.
    pub secure_cookie: bool,
    /// Slows down guessing.
    pub failure_delay: Duration,
    /// How long a session lasts after sign-in; the server forgets it then.
    pub session_ttl: Duration,
}

/// Sessions live in memory, so a restart logs everyone out. They also expire
/// on the server after `session_ttl`.
pub struct Sessions {
    config: AuthConfig,
    active: Mutex<HashMap<String, Session>>,
    /// Held while a failed login waits, so wrong guesses are made one at a
    /// time however many connections send them.
    guessing: tokio::sync::Mutex<()>,
}

impl Sessions {
    pub fn new(config: AuthConfig) -> Self {
        Self {
            config,
            active: Mutex::default(),
            guessing: tokio::sync::Mutex::default(),
        }
    }

    fn accepts(&self, token: &str) -> bool {
        let expected = self.config.admin_token.as_bytes();
        !expected.is_empty() && bool::from(token.as_bytes().ct_eq(expected))
    }

    pub(super) fn open(&self, identity: Identity) -> Result<String, ApiError> {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).map_err(|_| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                "No randomness",
            )
        })?;
        let id: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        let now = Instant::now();
        let mut active = self.active.lock().expect("sessions poisoned");
        active.retain(|_, session| session.expires > now);
        while active.len() >= MAX_SESSIONS {
            let oldest = active
                .iter()
                .min_by_key(|(_, session)| session.expires)
                .map(|(id, _)| id.clone());
            match oldest {
                Some(oldest) => active.remove(&oldest),
                None => break,
            };
        }
        active.insert(
            id.clone(),
            Session {
                expires: now + self.config.session_ttl,
                identity,
            },
        );
        Ok(id)
    }

    fn close(&self, id: &str) {
        self.active.lock().expect("sessions poisoned").remove(id);
    }

    /// Ends every session of a user, except `keep`: after a password change,
    /// a new role, or when the account is disabled or deleted. Streams they
    /// opened end with them.
    pub(super) fn close_user(&self, user_id: i64, keep: Option<&str>) {
        self.active
            .lock()
            .expect("sessions poisoned")
            .retain(|id, session| {
                session.identity.user_id != Some(user_id) || Some(id.as_str()) == keep
            });
    }

    /// This session's user has replaced the temporary password.
    pub(super) fn password_changed(&self, id: &str) {
        if let Some(session) = self.active.lock().expect("sessions poisoned").get_mut(id) {
            session.identity.must_change = false;
        }
    }

    /// The identity of an open session.
    fn identity(&self, id: &str) -> Option<Identity> {
        let mut active = self.active.lock().expect("sessions poisoned");
        match active.get(id) {
            Some(session) if session.expires > Instant::now() => Some(session.identity.clone()),
            Some(_) => {
                active.remove(id);
                None
            }
            None => None,
        }
    }

    fn is_open(&self, id: &str) -> bool {
        self.identity(id).is_some()
    }

    /// Resolves once the session has been closed, has expired or was evicted.
    /// Open WebSockets wait on this, so signing out ends them.
    pub async fn closed(&self, id: &str) {
        while self.is_open(id) {
            tokio::time::sleep(WATCH_EVERY).await;
        }
    }

    fn cookie(&self, value: &str, max_age: u64) -> String {
        self.cookie_for(COOKIE, value, "/api", "Strict", max_age)
    }

    /// A cookie that script cannot read. Over HTTPS it is also `Secure`.
    pub(super) fn cookie_for(
        &self,
        name: &str,
        value: &str,
        path: &str,
        same_site: &str,
        max_age: u64,
    ) -> String {
        let secure = if self.config.secure_cookie {
            "; Secure"
        } else {
            ""
        };
        format!(
            "{name}={value}; Path={path}; HttpOnly; SameSite={same_site}; Max-Age={max_age}{secure}"
        )
    }
}

pub(super) fn cookie_value<'a>(headers: &'a HeaderMap, wanted: &str) -> Option<&'a str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(name, _)| *name == wanted)
        .map(|(_, value)| value)
}

pub(super) fn session_id(headers: &HeaderMap) -> Option<&str> {
    cookie_value(headers, COOKIE)
}

/// What a user whose password must be replaced may still reach. The router is
/// nested, so the path may or may not still carry its prefix.
fn allowed_before_changing_password(request: &Request) -> bool {
    let path = request.uri().path();
    path.ends_with("/account/password")
        || (path.ends_with("/session") && matches!(*request.method(), Method::GET | Method::DELETE))
}

pub async fn require_session(
    State(state): State<ApiState>,
    mut request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let identity = session_id(request.headers()).and_then(|id| state.sessions.identity(id));
    let Some(identity) = identity else {
        return Err(ApiError::unauthorized());
    };
    if identity.must_change && !allowed_before_changing_password(&request) {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "password_change_required",
            "Change your password first",
        ));
    }
    request.extensions_mut().insert(identity);
    Ok(next.run(request).await)
}

/// Lets the request through only for this role or a higher one.
pub async fn require_role(role: Role, request: Request, next: Next) -> Result<Response, ApiError> {
    match request.extensions().get::<Identity>() {
        Some(identity) if identity.role >= role => Ok(next.run(request).await),
        Some(_) => Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            format!("This needs the {} role", role.as_str()),
        )),
        None => Err(ApiError::unauthorized()),
    }
}

/// Writes what each signed-in user changes to the audit log: the method and
/// route, the path it was sent to, who, and whether it worked.
pub async fn audit(State(state): State<ApiState>, request: Request, next: Next) -> Response {
    let reads = request.method() == Method::GET;
    let who = request.extensions().get::<Identity>().cloned();
    let route = request
        .extensions()
        .get::<axum::extract::MatchedPath>()
        .map(|p| p.as_str().to_string())
        .unwrap_or_default();
    let target = request.uri().path().to_string();
    let method = request.method().clone();
    let response = next.run(request).await;
    if let (false, Some(who), Some(audit)) = (reads, who, &state.audit) {
        let action = format!("{method} {}", route.trim_start_matches("/api/v1"));
        audit
            .record(&who.name, &action, &target, response.status().is_success())
            .await;
    }
    response
}

/// Rejects state changes and WebSocket upgrades started by another site.
pub async fn same_origin(request: Request, next: Next) -> Result<Response, ApiError> {
    let headers = request.headers();
    let reads = request.method() == Method::GET && !headers.contains_key(header::UPGRADE);
    if !reads && let Some(origin) = headers.get(header::ORIGIN) {
        let host = headers.get(header::HOST).and_then(|h| h.to_str().ok());
        let origin_host = origin
            .to_str()
            .ok()
            .and_then(|o| o.split_once("://"))
            .map(|(_, host)| host);
        if host.is_none() || origin_host != host {
            return Err(ApiError::new(
                StatusCode::FORBIDDEN,
                "forbidden",
                "Cross-origin request refused",
            ));
        }
    }
    Ok(next.run(request).await)
}

#[derive(Deserialize, ToSchema)]
pub struct Credentials {
    /// The admin token. Or a username and password, below.
    token: Option<String>,
    username: Option<String>,
    password: Option<String>,
}

/// Records a sign-in. The name is whatever the caller sent, so it is cut short.
async fn audit_sign_in(state: &ApiState, name: &str, ok: bool) {
    if let Some(audit) = &state.audit {
        let name: String = name.chars().take(64).collect();
        audit.record(&name, "sign in", "session", ok).await;
    }
}

#[utoipa::path(post, path = "/api/v1/session", request_body = Credentials,
    responses((status = 204, description = "Session cookie set"), (status = 401, body = ErrorBody)))]
pub async fn login(
    State(state): State<ApiState>,
    Json(credentials): Json<Credentials>,
) -> Result<Response, ApiError> {
    let signed_in = match (
        &credentials.token,
        &credentials.username,
        &credentials.password,
    ) {
        (Some(token), _, _) if state.sessions.accepts(token) => Some(Identity::token()),
        (None, Some(username), Some(password)) if state.password_login => match &state.users {
            Some(users) => users
                .authenticate(username, password)
                .await
                .ok()
                .map(|user| Identity::of(&user)),
            None => None,
        },
        _ => None,
    };
    let name = credentials
        .username
        .as_deref()
        .unwrap_or(TOKEN_USER)
        .to_string();
    let Some(identity) = signed_in else {
        audit_sign_in(&state, &name, false).await;
        // Wrong guesses are made one at a time, each after a pause.
        let _one_at_a_time = state.sessions.guessing.lock().await;
        tokio::time::sleep(state.sessions.config.failure_delay).await;
        return Err(ApiError::unauthorized());
    };
    audit_sign_in(&state, &identity.name, true).await;
    start_session(&state, identity)
}

/// Opens a session and answers with its cookie.
pub(super) fn start_session(state: &ApiState, identity: Identity) -> Result<Response, ApiError> {
    let cookie = session_cookie(state, identity)?;
    Ok((StatusCode::NO_CONTENT, [(header::SET_COOKIE, cookie)]).into_response())
}

/// Opens a session and returns the `Set-Cookie` value that carries it.
pub(super) fn session_cookie(state: &ApiState, identity: Identity) -> Result<String, ApiError> {
    let id = state.sessions.open(identity)?;
    Ok(state
        .sessions
        .cookie(&id, state.sessions.config.session_ttl.as_secs()))
}

#[derive(Serialize, ToSchema)]
pub struct WhoDto {
    username: String,
    /// `viewer`, `operator` or `admin`.
    role: String,
    /// `token`, `local` or `oidc`.
    source: String,
    /// Only the password change works until it is replaced.
    must_change: bool,
}

#[utoipa::path(get, path = "/api/v1/session",
    responses((status = 200, body = WhoDto), (status = 401, body = ErrorBody)))]
pub async fn check(Extension(who): Extension<Identity>) -> Json<WhoDto> {
    Json(WhoDto {
        username: who.name,
        role: who.role.as_str().into(),
        source: who.source.into(),
        must_change: who.must_change,
    })
}

#[utoipa::path(delete, path = "/api/v1/session", responses((status = 204)))]
pub async fn logout(State(state): State<ApiState>, headers: HeaderMap) -> Response {
    if let Some(id) = session_id(&headers) {
        state.sessions.close(id);
    }
    let cookie = state.sessions.cookie("", 0);
    (StatusCode::NO_CONTENT, [(header::SET_COOKIE, cookie)]).into_response()
}
