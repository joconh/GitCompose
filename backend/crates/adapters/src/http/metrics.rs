//! Prometheus metrics at `GET /api/v1/metrics`. Prometheus cannot hold a
//! session cookie, so the endpoint takes a bearer token of its own and exists
//! only when `METRICS_TOKEN` is set.

use std::fmt::Write;

use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use git_compose_domain::deploy::Outcome;
use git_compose_domain::service::SyncState;
use subtle::ConstantTimeEq;

use super::ApiState;
use super::error::{ApiError, ErrorBody};

pub struct Metrics {
    token: Vec<u8>,
}

impl Metrics {
    pub fn new(token: &str) -> Self {
        Self {
            token: token.as_bytes().to_vec(),
        }
    }

    fn accepts(&self, headers: &HeaderMap) -> bool {
        let given = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "));
        given.is_some_and(|g| !self.token.is_empty() && bool::from(g.as_bytes().ct_eq(&self.token)))
    }
}

const STATES: [SyncState; 5] = [
    SyncState::Synced,
    SyncState::OutOfSync,
    SyncState::Failed,
    SyncState::Progressing,
    SyncState::Unknown,
];

const OUTCOMES: [Outcome; 3] = [Outcome::Succeeded, Outcome::Failed, Outcome::Skipped];

/// A label value as the exposition format wants it.
fn escape(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}

fn family(out: &mut String, name: &str, kind: &str, help: &str) {
    let _ = writeln!(out, "# HELP {name} {help}\n# TYPE {name} {kind}");
}

#[utoipa::path(get, path = "/api/v1/metrics",
    description = "Prometheus text format. Only exists when METRICS_TOKEN is set; send it as `Authorization: Bearer <token>`.",
    responses((status = 200, description = "Metrics", content_type = "text/plain"), (status = 401, body = ErrorBody)))]
pub async fn scrape(
    State(state): State<ApiState>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let metrics = state.metrics.clone().ok_or_else(ApiError::unauthorized)?;
    if !metrics.accepts(&headers) {
        return Err(ApiError::unauthorized());
    }
    let mut out = String::new();

    family(&mut out, "gitcompose_info", "gauge", "The running version.");
    let _ = writeln!(
        out,
        "gitcompose_info{{version=\"{}\"}} 1",
        env!("CARGO_PKG_VERSION")
    );

    let sync = state.sync.status().await;
    family(
        &mut out,
        "gitcompose_last_sync_ok",
        "gauge",
        "1 if the last sync succeeded.",
    );
    let _ = writeln!(out, "gitcompose_last_sync_ok {}", u8::from(sync.is_running));
    family(
        &mut out,
        "gitcompose_last_sync_timestamp_seconds",
        "gauge",
        "When the last sync finished, in Unix time; 0 before the first.",
    );
    let _ = writeln!(
        out,
        "gitcompose_last_sync_timestamp_seconds {}",
        sync.last_sync.map_or(0, |t| t.timestamp())
    );

    let services = state.statuses.all().await;
    family(
        &mut out,
        "gitcompose_services_error",
        "gauge",
        "1 if the services could not be read, so the per-service metrics are missing.",
    );
    let _ = writeln!(
        out,
        "gitcompose_services_error {}",
        u8::from(services.is_err())
    );
    let services = services.unwrap_or_default();

    family(
        &mut out,
        "gitcompose_services",
        "gauge",
        "Services by sync state.",
    );
    for wanted in STATES {
        let n = services.iter().filter(|s| s.state == wanted).count();
        let _ = writeln!(
            out,
            "gitcompose_services{{state=\"{}\"}} {n}",
            wanted.as_str()
        );
    }

    family(
        &mut out,
        "gitcompose_service_sync_state",
        "gauge",
        "1 for the sync state a service is in.",
    );
    for service in &services {
        let name = escape(&service.name);
        for state in STATES {
            let _ = writeln!(
                out,
                "gitcompose_service_sync_state{{service=\"{name}\",state=\"{}\"}} {}",
                state.as_str(),
                u8::from(service.state == state)
            );
        }
    }
    family(
        &mut out,
        "gitcompose_service_paused",
        "gauge",
        "1 if automatic sync is paused by a rollback.",
    );
    for service in &services {
        let _ = writeln!(
            out,
            "gitcompose_service_paused{{service=\"{}\"}} {}",
            escape(&service.name),
            u8::from(service.paused.is_some())
        );
    }

    family(
        &mut out,
        "gitcompose_service_last_deploy_timestamp_seconds",
        "gauge",
        "When the latest deploy finished, in Unix time.",
    );
    family(
        &mut out,
        "gitcompose_service_last_deploy_success",
        "gauge",
        "1 if the latest deploy succeeded.",
    );
    family(
        &mut out,
        "gitcompose_service_recent_deploys",
        "gauge",
        "Deploys kept in the history (the last 50), by outcome.",
    );
    for service in &services {
        let name = escape(&service.name);
        let Ok(recent) = state.deploy_log.recent(&service.name).await else {
            continue;
        };
        if let Some(last) = recent.first() {
            let _ = writeln!(
                out,
                "gitcompose_service_last_deploy_timestamp_seconds{{service=\"{name}\"}} {}",
                last.finished_at.timestamp()
            );
            let _ = writeln!(
                out,
                "gitcompose_service_last_deploy_success{{service=\"{name}\"}} {}",
                u8::from(last.outcome == Outcome::Succeeded)
            );
        }
        for outcome in OUTCOMES {
            let n = recent.iter().filter(|r| r.outcome == outcome).count();
            let _ = writeln!(
                out,
                "gitcompose_service_recent_deploys{{service=\"{name}\",outcome=\"{}\"}} {n}",
                outcome.as_str()
            );
        }
    }

    let mut response = (StatusCode::OK, out).into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/plain; version=0.0.4; charset=utf-8"),
    );
    Ok(response)
}
