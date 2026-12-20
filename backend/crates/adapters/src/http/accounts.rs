//! Managing users, changing your own password, the audit log, and what the
//! login page should offer.

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response as HttpResponse};
use axum::{Extension, Json};
use git_compose_application::error::Error;
use git_compose_domain::user::{Role, User};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::auth::{Identity, cookie_value, session_cookie, session_id};
use super::error::{ApiError, ErrorBody};
use super::oidc::{STATE_COOKIE, landing};
use super::{ApiState, dto};

type Response<T> = Result<Json<T>, ApiError>;

fn users(state: &ApiState) -> Result<&git_compose_application::Users, ApiError> {
    state
        .users
        .as_deref()
        .ok_or_else(|| ApiError::not_found("Users are not enabled"))
}

#[derive(Serialize, ToSchema)]
pub struct UserDto {
    id: i64,
    username: String,
    /// `viewer`, `operator` or `admin`.
    role: String,
    /// `local` or `oidc`.
    source: String,
    email: Option<String>,
    disabled: bool,
    must_change: bool,
    created_at: String,
    last_login: Option<String>,
}

impl From<User> for UserDto {
    fn from(user: User) -> Self {
        Self {
            id: user.id,
            username: user.username,
            role: user.role.as_str().into(),
            source: user.source.as_str().into(),
            email: user.email,
            disabled: user.disabled,
            must_change: user.must_change,
            created_at: dto::timestamp(user.created_at),
            last_login: user.last_login.map(dto::timestamp),
        }
    }
}

fn role(value: &str) -> Result<Role, ApiError> {
    Role::parse(value).ok_or_else(|| {
        ApiError::from(Error::Invalid(
            "The role is viewer, operator or admin".into(),
        ))
    })
}

#[utoipa::path(get, path = "/api/v1/users", responses((status = 200, body = Vec<UserDto>)))]
pub async fn list(State(state): State<ApiState>) -> Response<Vec<UserDto>> {
    let all = users(&state)?.list().await?;
    Ok(Json(all.into_iter().map(UserDto::from).collect()))
}

#[derive(Deserialize, ToSchema)]
pub struct NewUserRequest {
    username: String,
    password: String,
    role: String,
}

/// The password is temporary: the user must replace it when they sign in.
#[utoipa::path(post, path = "/api/v1/users", request_body = NewUserRequest,
    responses((status = 201, body = UserDto), (status = 422, body = ErrorBody)))]
pub async fn create(
    State(state): State<ApiState>,
    Json(request): Json<NewUserRequest>,
) -> Result<(StatusCode, Json<UserDto>), ApiError> {
    let user = users(&state)?
        .create(&request.username, &request.password, role(&request.role)?)
        .await?;
    Ok((StatusCode::CREATED, Json(user.into())))
}

#[derive(Deserialize, ToSchema)]
pub struct UserChange {
    role: Option<String>,
    disabled: Option<bool>,
}

/// A new role, or disabling the account, ends the user's open sessions.
#[utoipa::path(patch, path = "/api/v1/users/{id}", request_body = UserChange,
    params(("id" = i64, Path)),
    responses((status = 200, body = UserDto), (status = 404, body = ErrorBody),
        (status = 422, body = ErrorBody)))]
pub async fn change(
    State(state): State<ApiState>,
    Path(id): Path<i64>,
    Json(change): Json<UserChange>,
) -> Response<UserDto> {
    let users = users(&state)?;
    let mut user = users
        .get(id)
        .await?
        .ok_or_else(|| ApiError::not_found(format!("User {id} not found")))?;
    if let Some(new) = change.role.as_deref() {
        user = users.set_role(id, role(new)?).await?;
    }
    if let Some(disabled) = change.disabled {
        user = users.set_disabled(id, disabled).await?;
    }
    state.sessions.close_user(id, None);
    Ok(Json(user.into()))
}

#[utoipa::path(delete, path = "/api/v1/users/{id}", params(("id" = i64, Path)),
    responses((status = 204), (status = 404, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn delete(
    State(state): State<ApiState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    users(&state)?.delete(id).await?;
    state.sessions.close_user(id, None);
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
pub struct PasswordReset {
    password: String,
}

/// A temporary password: the user must replace it, and is signed out now.
#[utoipa::path(post, path = "/api/v1/users/{id}/password", request_body = PasswordReset,
    params(("id" = i64, Path)),
    responses((status = 204), (status = 404, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn reset_password(
    State(state): State<ApiState>,
    Path(id): Path<i64>,
    Json(request): Json<PasswordReset>,
) -> Result<StatusCode, ApiError> {
    users(&state)?.reset_password(id, &request.password).await?;
    state.sessions.close_user(id, None);
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
pub struct PasswordChange {
    current: String,
    new: String,
}

/// Your own password. Your other sessions end; this one stays.
#[utoipa::path(post, path = "/api/v1/account/password", request_body = PasswordChange,
    responses((status = 204), (status = 422, body = ErrorBody)))]
pub async fn change_password(
    State(state): State<ApiState>,
    Extension(who): Extension<Identity>,
    headers: HeaderMap,
    Json(request): Json<PasswordChange>,
) -> Result<StatusCode, ApiError> {
    let Some(id) = who.user_id else {
        return Err(Error::Invalid("The admin token has no password".into()).into());
    };
    users(&state)?
        .change_password(id, &request.current, &request.new)
        .await?;
    state.sessions.close_user(id, session_id(&headers));
    if let Some(current) = session_id(&headers) {
        state.sessions.password_changed(current);
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize, ToSchema)]
pub struct AuditDto {
    at: String,
    actor: String,
    action: String,
    target: String,
    /// `ok` or `failed`.
    outcome: String,
}

#[utoipa::path(get, path = "/api/v1/audit", responses((status = 200, body = Vec<AuditDto>)))]
pub async fn audit(State(state): State<ApiState>) -> Response<Vec<AuditDto>> {
    let log = state
        .audit
        .as_ref()
        .ok_or_else(|| ApiError::not_found("The audit log is not enabled"))?;
    let entries = log.recent(500).await?;
    Ok(Json(
        entries
            .into_iter()
            .map(|e| AuditDto {
                at: dto::timestamp(e.at),
                actor: e.actor,
                action: e.action,
                target: e.target,
                outcome: e.outcome,
            })
            .collect(),
    ))
}

#[derive(Serialize, ToSchema)]
pub struct OidcOffer {
    /// What the button says: "Sign in with {name}".
    name: String,
}

/// What the sign-in page should offer. Needs no session.
#[derive(Serialize, ToSchema)]
pub struct AuthConfigDto {
    /// Usernames and passwords are on.
    users: bool,
    /// The password form is shown. Off with `OIDC_LOCAL_LOGIN=false`.
    password_login: bool,
    oidc: Option<OidcOffer>,
}

#[utoipa::path(get, path = "/api/v1/auth/config", responses((status = 200, body = AuthConfigDto)))]
pub async fn auth_config(State(state): State<ApiState>) -> Json<AuthConfigDto> {
    Json(AuthConfigDto {
        users: state.users.is_some(),
        password_login: state.users.is_some() && state.password_login,
        oidc: state.oidc.as_ref().map(|o| OidcOffer {
            name: o.name().to_string(),
        }),
    })
}

const OIDC_PATH: &str = "/api/v1/oidc";

/// The cookie lives for the sign-in only. Lax, not Strict: the provider
/// sends the browser back to us from another site.
fn state_cookie(state: &ApiState, value: &str, max_age: u64) -> String {
    state
        .sessions
        .cookie_for(STATE_COOKIE, value, OIDC_PATH, "Lax", max_age)
}

fn back(state: &ApiState, error: Option<&str>, set: Vec<String>) -> HttpResponse {
    let mut response = Redirect::to(&landing(error)).into_response();
    for cookie in set.into_iter().chain([state_cookie(state, "", 0)]) {
        if let Ok(value) = cookie.parse() {
            response.headers_mut().append(header::SET_COOKIE, value);
        }
    }
    response
}

/// Sends the browser to the identity provider.
#[utoipa::path(get, path = "/api/v1/oidc/login",
    responses((status = 303, description = "Redirect to the provider"), (status = 404, body = ErrorBody)))]
pub async fn oidc_login(State(state): State<ApiState>) -> Result<HttpResponse, ApiError> {
    let oidc = state
        .oidc
        .as_ref()
        .ok_or_else(|| ApiError::not_found("OIDC is not enabled"))?;
    match oidc.start().await {
        Ok((url, remember)) => {
            let mut response = Redirect::to(&url).into_response();
            if let Ok(cookie) = state_cookie(&state, &remember, 600).parse() {
                response.headers_mut().append(header::SET_COOKIE, cookie);
            }
            Ok(response)
        }
        Err(reason) => {
            tracing::warn!(%reason, "OIDC sign-in could not start");
            Ok(back(
                &state,
                Some("The identity provider is not reachable"),
                vec![],
            ))
        }
    }
}

#[derive(Deserialize)]
pub struct CallbackQuery {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

/// Where the provider sends the browser back to.
#[utoipa::path(get, path = "/api/v1/oidc/callback",
    responses((status = 303, description = "Redirect to the dashboard"), (status = 404, body = ErrorBody)))]
pub async fn oidc_callback(
    State(state): State<ApiState>,
    headers: HeaderMap,
    Query(query): Query<CallbackQuery>,
) -> Result<HttpResponse, ApiError> {
    let (Some(oidc), Some(users)) = (state.oidc.as_ref(), state.users.as_ref()) else {
        return Err(ApiError::not_found("OIDC is not enabled"));
    };
    let audit = |who: String, ok: bool| {
        let state = state.clone();
        async move {
            if let Some(audit) = &state.audit {
                let who: String = who.chars().take(64).collect();
                audit.record(&who, "sign in (oidc)", "session", ok).await;
            }
        }
    };
    if let Some(reason) = query.error {
        tracing::warn!(%reason, "the identity provider refused the sign-in");
        return Ok(back(
            &state,
            Some("The identity provider refused the sign-in"),
            vec![],
        ));
    }
    // The state in the URL must be the one this browser was given.
    let remembered = cookie_value(&headers, STATE_COOKIE);
    let (Some(code), Some(returned)) = (query.code, query.state) else {
        return Ok(back(&state, Some("Sign-in failed"), vec![]));
    };
    if remembered != Some(returned.as_str()) {
        return Ok(back(&state, Some("Sign-in failed: start again"), vec![]));
    }
    let claims = match oidc.finish(&code, &returned).await {
        Ok(claims) => claims,
        Err(reason) => {
            tracing::warn!(%reason, "OIDC sign-in failed");
            audit("oidc".into(), false).await;
            return Ok(back(&state, Some("Sign-in failed"), vec![]));
        }
    };
    let user = users
        .sign_in_with_oidc(
            &claims.subject,
            &claims.name_hint,
            claims.email.as_deref(),
            claims.role,
        )
        .await;
    match user {
        Ok(user) => {
            audit(user.username.clone(), true).await;
            let cookie = session_cookie(&state, Identity::of(&user))?;
            Ok(back(&state, None, vec![cookie]))
        }
        Err(Error::Invalid(message)) => {
            audit(claims.name_hint, false).await;
            Ok(back(&state, Some(&message), vec![]))
        }
        Err(other) => Err(other.into()),
    }
}
