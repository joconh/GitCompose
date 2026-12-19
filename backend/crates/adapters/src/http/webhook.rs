//! A push webhook from the Git host, so a change deploys without waiting for
//! the next poll. It has no session: the signature of the body is the only
//! credential, and it is on only when a secret is configured.

use std::sync::atomic::{AtomicBool, Ordering};

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use subtle::ConstantTimeEq;

use super::ApiState;
use super::error::{ApiError, ErrorBody};

/// A push event is small; anything larger is not one.
pub const MAX_BODY: usize = 1024 * 1024;

/// Shortest secret accepted, so a guessable one is refused at startup.
pub const MIN_SECRET: usize = 16;

pub struct Webhook {
    secret: Vec<u8>,
    /// A sync is waiting to start, so another request need not queue one: it
    /// would fetch what that one fetches.
    queued: AtomicBool,
}

impl Webhook {
    pub fn new(secret: &str) -> Self {
        Self {
            secret: secret.as_bytes().to_vec(),
            queued: AtomicBool::new(false),
        }
    }

    /// `signature` is `sha256=<hex>` (GitHub, Gitea) or bare hex (Gitea's own
    /// header). The comparison does not stop at the first differing byte.
    fn verifies(&self, body: &[u8], signature: &str) -> bool {
        let hex = signature.strip_prefix("sha256=").unwrap_or(signature);
        let Some(expected) = decode_hex(hex) else {
            return false;
        };
        let mut mac =
            Hmac::<Sha256>::new_from_slice(&self.secret).expect("HMAC accepts a key of any length");
        mac.update(body);
        mac.verify_slice(&expected).is_ok()
    }

    /// GitLab sends the secret itself, not a signature of the body, in
    /// `X-Gitlab-Token`. The comparison does not stop at the first differing byte.
    fn accepts_token(&self, token: &str) -> bool {
        !self.secret.is_empty() && bool::from(token.as_bytes().ct_eq(&self.secret))
    }
}

fn decode_hex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || !text.is_ascii() {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok())
        .collect()
}

/// The signature the Git host would send for `body`; for tests and for anyone
/// setting up a sender by hand.
pub fn sign(secret: &str, body: &[u8]) -> String {
    let mut mac =
        Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("HMAC accepts any key length");
    mac.update(body);
    let bytes = mac.finalize().into_bytes();
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!("sha256={hex}")
}

fn header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|v| v.to_str().ok())
}

/// Syncs now. The answer comes at once: Git hosts give up after about ten
/// seconds, and a sync can deploy for much longer.
#[utoipa::path(post, path = "/api/v1/webhook",
    description = "Only exists when WEBHOOK_SECRET is set. The body must be signed: X-Hub-Signature-256 (sha256=<hex>, HMAC-SHA256 of the body) or X-Gitea-Signature (hex); or, from GitLab, X-Gitlab-Token must equal the secret.",
    responses(
        (status = 202, description = "A sync was started or is already waiting"),
        (status = 200, description = "A ping, or an event that is not a push"),
        (status = 401, body = ErrorBody),
        (status = 413, description = "The body is larger than 1 MiB"),
    ))]
pub async fn receive(
    State(state): State<ApiState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<StatusCode, ApiError> {
    // The route exists only with a secret; this is the same answer as for none.
    let webhook = state.webhook.clone().ok_or_else(ApiError::unauthorized)?;
    let authorized = if let Some(signature) =
        header(&headers, "x-hub-signature-256").or_else(|| header(&headers, "x-gitea-signature"))
    {
        webhook.verifies(&body, signature)
    } else if let Some(token) = header(&headers, "x-gitlab-token") {
        webhook.accepts_token(token)
    } else {
        return Err(ApiError::unauthorized());
    };
    if !authorized {
        tracing::warn!("a webhook with a wrong signature was refused");
        return Err(ApiError::unauthorized());
    }

    let event = match header(&headers, "x-gitlab-event") {
        // GitLab names its events in words; its push is "Push Hook".
        Some("Push Hook") => "push",
        Some(_) => "other",
        None => header(&headers, "x-github-event")
            .or_else(|| header(&headers, "x-gitea-event"))
            .unwrap_or("push"),
    };
    if event != "push" {
        // `ping` is sent when the webhook is created; others are not ours.
        return Ok(StatusCode::OK);
    }
    // Pushes to other branches also end here: the sync fetches only the
    // tracked one and finds nothing new.
    if webhook.queued.swap(true, Ordering::SeqCst) {
        return Ok(StatusCode::ACCEPTED);
    }
    let synchronizer = state.sync.clone();
    tokio::spawn(async move {
        // Cleared once this sync has its turn: until then, a later push would
        // be fetched by it anyway.
        let started = || webhook.queued.store(false, Ordering::SeqCst);
        if let Err(error) = synchronizer.run_notifying(started).await {
            tracing::error!(%error, "sync started by a webhook failed");
        }
    });
    Ok(StatusCode::ACCEPTED)
}
