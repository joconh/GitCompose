//! Inbound adapter: the `/api/v1` HTTP and WebSocket API.

mod accounts;
mod auth;
mod dto;
mod error;
mod handlers;
mod metrics;
pub mod oidc;
mod streams;
mod webhook;

use std::sync::Arc;

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::middleware;
use axum::routing::{delete, get, patch, post};
use git_compose_application::ports::{ContainerStreams, SystemMaintenance};
use git_compose_application::{
    ActionRunner, Audit, Backups, ContainerOperator, DeployLog, Deployer, ImageUpdates, Inspector,
    Rollbacks, SyncStatuses, Synchronizer, Users,
};
use git_compose_domain::user::Role;
use utoipa::OpenApi;

pub use auth::{AuthConfig, SESSION_TTL};
pub use webhook::{MIN_SECRET, sign};

/// Shortest `METRICS_TOKEN` accepted.
pub const MIN_METRICS_TOKEN: usize = MIN_SECRET;

#[derive(Clone)]
pub struct ApiState {
    sync: Arc<Synchronizer>,
    deployer: Arc<Deployer>,
    inspector: Arc<Inspector>,
    statuses: Arc<SyncStatuses>,
    deploy_log: Arc<DeployLog>,
    backups: Arc<Backups>,
    rollbacks: Arc<Rollbacks>,
    images: Arc<ImageUpdates>,
    operator: Arc<ContainerOperator>,
    actions: Arc<ActionRunner>,
    streams: Arc<dyn ContainerStreams>,
    system: Arc<dyn SystemMaintenance>,
    sessions: Arc<auth::Sessions>,
    webhook: Option<Arc<webhook::Webhook>>,
    metrics: Option<Arc<metrics::Metrics>>,
    users: Option<Arc<Users>>,
    audit: Option<Arc<Audit>>,
    oidc: Option<Arc<oidc::Oidc>>,
    /// The username and password form works.
    password_login: bool,
}

impl ApiState {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        sync: Arc<Synchronizer>,
        deployer: Arc<Deployer>,
        inspector: Arc<Inspector>,
        statuses: Arc<SyncStatuses>,
        deploy_log: Arc<DeployLog>,
        backups: Arc<Backups>,
        rollbacks: Arc<Rollbacks>,
        images: Arc<ImageUpdates>,
        operator: Arc<ContainerOperator>,
        actions: Arc<ActionRunner>,
        streams: Arc<dyn ContainerStreams>,
        system: Arc<dyn SystemMaintenance>,
        auth: AuthConfig,
    ) -> Self {
        Self {
            sync,
            deployer,
            inspector,
            statuses,
            deploy_log,
            backups,
            rollbacks,
            images,
            operator,
            actions,
            streams,
            system,
            sessions: Arc::new(auth::Sessions::new(auth)),
            webhook: None,
            metrics: None,
            users: None,
            audit: None,
            oidc: None,
            password_login: true,
        }
    }

    /// Turns on user accounts and the audit log. Without them only the admin
    /// token signs in.
    pub fn with_users(mut self, users: Arc<Users>, audit: Arc<Audit>) -> Self {
        self.users = Some(users);
        self.audit = Some(audit);
        self
    }

    /// Offers sign-in through an OpenID Connect provider. Needs users.
    pub fn with_oidc(mut self, oidc: oidc::OidcConfig) -> Self {
        self.oidc = Some(Arc::new(oidc::Oidc::new(oidc)));
        self
    }

    /// Hides and refuses the username and password form (the admin token
    /// still works).
    pub fn without_password_login(mut self) -> Self {
        self.password_login = false;
        self
    }

    /// Serves Prometheus metrics at `GET /api/v1/metrics` for this bearer token.
    pub fn with_metrics(mut self, token: &str) -> Self {
        self.metrics = Some(Arc::new(metrics::Metrics::new(token)));
        self
    }

    /// Accepts signed push webhooks at `POST /api/v1/webhook`.
    pub fn with_webhook(mut self, secret: &str) -> Self {
        self.webhook = Some(Arc::new(webhook::Webhook::new(secret)));
        self
    }
}

pub fn router(state: ApiState) -> Router {
    // Every route sits in one of these groups, and each group asks for a role.
    // `tests/http.rs` checks that no route of the API description is left out.
    let viewer = Router::new()
        .route("/session", get(auth::check).delete(auth::logout))
        .route("/account/password", post(accounts::change_password))
        .route("/status", get(handlers::status))
        .route("/services", get(handlers::services))
        .route("/sync/services", get(handlers::service_sync))
        .route("/images/updates", get(handlers::image_updates))
        .route("/services/{name}/containers", get(handlers::containers))
        .route("/services/{name}/deploys", get(handlers::deploys))
        .route("/services/{name}/backups", get(handlers::backups))
        .route("/containers/{id}/stats", get(streams::stats))
        .route("/system/usage", get(handlers::disk_usage))
        .route_layer(middleware::from_fn(|r, n| {
            auth::require_role(Role::Viewer, r, n)
        }));
    let operator = Router::new()
        .route("/sync", post(handlers::sync))
        .route("/sync/preview", post(handlers::sync_preview))
        .route("/services/{name}/deployments", post(handlers::deploy))
        .route("/services/{name}/rollback", post(handlers::rollback))
        .route("/services/{name}/resume", post(handlers::resume))
        .route("/services/{name}/files", get(handlers::files))
        .route("/services/{name}/secrets", get(handlers::secrets))
        .route(
            "/services/{name}/secrets/files",
            get(handlers::secret_files),
        )
        .route("/services/{name}/diff", get(handlers::diff))
        .route("/services/{name}/actions", get(handlers::actions))
        .route("/services/{name}/actions/runs", get(handlers::action_runs))
        .route(
            "/services/{name}/actions/{action}",
            post(handlers::run_action),
        )
        .route("/containers/{id}/logs", get(streams::logs))
        .route(
            "/containers/{id}/{action}",
            post(handlers::container_action),
        )
        .route_layer(middleware::from_fn(|r, n| {
            auth::require_role(Role::Operator, r, n)
        }));
    let mut admin = Router::new()
        .route(
            "/services/{name}/backups/{backup}",
            delete(handlers::delete_backup),
        )
        .route("/system/prune", post(handlers::prune));
    if state.users.is_some() {
        admin = admin
            .route("/users", get(accounts::list).post(accounts::create))
            .route(
                "/users/{id}",
                patch(accounts::change).delete(accounts::delete),
            )
            .route("/users/{id}/password", post(accounts::reset_password))
            .route("/audit", get(accounts::audit));
    }
    let admin = admin.route_layer(middleware::from_fn(|r, n| {
        auth::require_role(Role::Admin, r, n)
    }));
    let protected = Router::new()
        .merge(viewer)
        .merge(operator)
        .merge(admin)
        .route_layer(middleware::from_fn_with_state(state.clone(), auth::audit))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            auth::require_session,
        ));

    let mut api = Router::new()
        .route("/v1/session", post(auth::login))
        .route("/v1/health", get(handlers::health))
        .route("/v1/auth/config", get(accounts::auth_config));
    if state.oidc.is_some() && state.users.is_some() {
        api = api
            .route("/v1/oidc/login", get(accounts::oidc_login))
            .route("/v1/oidc/callback", get(accounts::oidc_callback));
    }
    if state.webhook.is_some() {
        api = api.route(
            "/v1/webhook",
            post(webhook::receive).layer(DefaultBodyLimit::max(webhook::MAX_BODY)),
        );
    }
    if state.metrics.is_some() {
        api = api.route("/v1/metrics", get(metrics::scrape));
    }
    let api = api
        .nest("/v1", protected)
        .fallback(error::unknown_route)
        .layer(middleware::from_fn(auth::same_origin))
        .with_state(state);

    Router::new().nest("/api", api)
}

#[derive(OpenApi)]
#[openapi(
    info(title = "git-compose", version = env!("CARGO_PKG_VERSION")),
    paths(
        auth::login,
        auth::check,
        auth::logout,
        handlers::health,
        webhook::receive,
        metrics::scrape,
        handlers::status,
        handlers::sync,
        handlers::sync_preview,
        handlers::services,
        handlers::service_sync,
        accounts::list,
        accounts::create,
        accounts::change,
        accounts::delete,
        accounts::reset_password,
        accounts::change_password,
        accounts::audit,
        accounts::auth_config,
        accounts::oidc_login,
        accounts::oidc_callback,
        handlers::image_updates,
        handlers::deploy,
        handlers::rollback,
        handlers::resume,
        handlers::containers,
        handlers::files,
        handlers::secrets,
        handlers::secret_files,
        handlers::deploys,
        handlers::diff,
        handlers::backups,
        handlers::delete_backup,
        handlers::actions,
        handlers::action_runs,
        handlers::run_action,
        handlers::container_action,
        handlers::disk_usage,
        handlers::prune,
    ),
    components(schemas(dto::StatsDto, error::ErrorBody))
)]
struct ApiDoc;

/// The API description. The WebSocket stats message is listed as a schema.
pub fn openapi() -> serde_json::Value {
    serde_json::to_value(ApiDoc::openapi()).expect("the document is valid JSON")
}
