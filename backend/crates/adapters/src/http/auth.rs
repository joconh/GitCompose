//! A single admin token buys a random session id, kept in an HttpOnly cookie.
//! Browsers send it on WebSocket upgrades too.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::Json;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use subtle::ConstantTimeEq;
use utoipa::ToSchema;

use super::ApiState;
use super::error::{ApiError, ErrorBody};

const COOKIE: &str = "gc_session";
/// Browsers are told the same lifetime the server enforces.
pub const SESSION_TTL: Duration = Duration::from_secs(30 * 24 * 3600);

/// Signing in again from a new browser closes the oldest session beyond this.
const MAX_SESSIONS: usize = 50;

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
    /// Session id to when it expires.
    active: Mutex<HashMap<String, Instant>>,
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

    fn open(&self) -> Result<String, ApiError> {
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
        active.retain(|_, expires| *expires > now);
        while active.len() >= MAX_SESSIONS {
            let oldest = active
                .iter()
                .min_by_key(|(_, expires)| **expires)
                .map(|(id, _)| id.clone());
            match oldest {
                Some(oldest) => active.remove(&oldest),
                None => break,
            };
        }
        active.insert(id.clone(), now + self.config.session_ttl);
        Ok(id)
    }

    fn close(&self, id: &str) {
        self.active.lock().expect("sessions poisoned").remove(id);
    }

    fn is_open(&self, id: &str) -> bool {
        let mut active = self.active.lock().expect("sessions poisoned");
        match active.get(id) {
            Some(expires) if *expires > Instant::now() => true,
            Some(_) => {
                active.remove(id);
                false
            }
            None => false,
        }
    }

    /// Resolves once the session has been closed, has expired or was evicted.
    /// Open WebSockets wait on this, so signing out ends them.
    pub async fn closed(&self, id: &str) {
        while self.is_open(id) {
            tokio::time::sleep(WATCH_EVERY).await;
        }
    }

    fn cookie(&self, value: &str, max_age: u64) -> String {
        let secure = if self.config.secure_cookie {
            "; Secure"
        } else {
            ""
        };
        format!("{COOKIE}={value}; Path=/api; HttpOnly; SameSite=Strict; Max-Age={max_age}{secure}")
    }
}

pub(super) fn session_id(headers: &HeaderMap) -> Option<&str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(name, _)| *name == COOKIE)
        .map(|(_, value)| value)
}

pub async fn require_session(
    State(state): State<ApiState>,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    match session_id(request.headers()) {
        Some(id) if state.sessions.is_open(id) => Ok(next.run(request).await),
        _ => Err(ApiError::unauthorized()),
    }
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
    token: String,
}

#[utoipa::path(post, path = "/api/v1/session", request_body = Credentials,
    responses((status = 204, description = "Session cookie set"), (status = 401, body = ErrorBody)))]
pub async fn login(
    State(state): State<ApiState>,
    Json(credentials): Json<Credentials>,
) -> Result<Response, ApiError> {
    if !state.sessions.accepts(&credentials.token) {
        let _one_at_a_time = state.sessions.guessing.lock().await;
        tokio::time::sleep(state.sessions.config.failure_delay).await;
        return Err(ApiError::unauthorized());
    }
    let id = state.sessions.open()?;
    let cookie = state
        .sessions
        .cookie(&id, state.sessions.config.session_ttl.as_secs());
    Ok((StatusCode::NO_CONTENT, [(header::SET_COOKIE, cookie)]).into_response())
}

#[utoipa::path(get, path = "/api/v1/session",
    responses((status = 204, description = "Logged in"), (status = 401, body = ErrorBody)))]
pub async fn check() -> StatusCode {
    StatusCode::NO_CONTENT
}

#[utoipa::path(delete, path = "/api/v1/session", responses((status = 204)))]
pub async fn logout(State(state): State<ApiState>, headers: HeaderMap) -> Response {
    if let Some(id) = session_id(&headers) {
        state.sessions.close(id);
    }
    let cookie = state.sessions.cookie("", 0);
    (StatusCode::NO_CONTENT, [(header::SET_COOKIE, cookie)]).into_response()
}
