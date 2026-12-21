use std::collections::BTreeMap;
use std::future::Future;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use git_compose_application::error::{Error, Result as AppResult};
use git_compose_application::ports::ContainerAction;

use super::ApiState;
use super::dto::*;
use super::error::{ApiError, ErrorBody};

type Response<T> = Result<Json<T>, ApiError>;
type NoContent = Result<StatusCode, ApiError>;

/// Runs a state change to completion even if the client disconnects: axum
/// drops the handler then, which would abandon a deploy halfway.
async fn detached<T: Send + 'static>(
    work: impl Future<Output = AppResult<T>> + Send + 'static,
) -> Result<T, ApiError> {
    tokio::spawn(work)
        .await
        .map_err(|e| ApiError::from(Error::External(e.to_string())))?
        .map_err(ApiError::from)
}

fn each<T, D: From<T>>(items: Vec<T>) -> Json<Vec<D>> {
    Json(items.into_iter().map(D::from).collect())
}

/// For the container health check and uptime monitors. Needs no session and
/// reveals nothing about the deployment.
#[utoipa::path(get, path = "/api/v1/health", responses((status = 200, body = HealthDto)))]
pub async fn health() -> Json<HealthDto> {
    Json(HealthDto::ok())
}

#[utoipa::path(get, path = "/api/v1/status", responses((status = 200, body = StatusDto)))]
pub async fn status(State(state): State<ApiState>) -> Json<StatusDto> {
    Json(state.sync.status().await.into())
}

#[utoipa::path(post, path = "/api/v1/sync",
    responses((status = 200, body = StatusDto), (status = 502, body = ErrorBody)))]
pub async fn sync(State(state): State<ApiState>) -> Response<StatusDto> {
    let synchronizer = state.sync.clone();
    detached(async move {
        synchronizer.run().await?;
        Ok(Json(synchronizer.status().await.into()))
    })
    .await
}

/// Fetches and says what a sync would do. Deploys nothing and moves nothing.
#[utoipa::path(post, path = "/api/v1/sync/preview",
    responses((status = 200, body = SyncPreviewDto), (status = 422, body = ErrorBody), (status = 502, body = ErrorBody)))]
pub async fn sync_preview(State(state): State<ApiState>) -> Response<SyncPreviewDto> {
    Ok(Json(state.sync.preview().await?.into()))
}

#[utoipa::path(get, path = "/api/v1/services", responses((status = 200, body = Vec<ServiceDto>)))]
pub async fn services(State(state): State<ApiState>) -> Response<Vec<ServiceDto>> {
    Ok(each(state.inspector.services().await?))
}

/// Whether each service matches what Git asks for.
#[utoipa::path(get, path = "/api/v1/sync/services",
    responses((status = 200, body = Vec<ServiceSyncDto>), (status = 502, body = ErrorBody)))]
pub async fn service_sync(State(state): State<ApiState>) -> Response<Vec<ServiceSyncDto>> {
    Ok(each(state.statuses.all().await?))
}

#[utoipa::path(get, path = "/api/v1/images/updates",
    responses((status = 200, body = Vec<ImageUpdateDto>)))]
pub async fn image_updates(State(state): State<ApiState>) -> Response<Vec<ImageUpdateDto>> {
    Ok(each(state.images.all().await?))
}

#[utoipa::path(post, path = "/api/v1/services/{name}/deployments",
    params(("name" = String, Path)),
    responses((status = 204), (status = 404, body = ErrorBody), (status = 502, body = ErrorBody)))]
pub async fn deploy(State(state): State<ApiState>, Path(name): Path<String>) -> NoContent {
    detached(async move { state.deployer.deploy(&name).await }).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(post, path = "/api/v1/services/{name}/rollback", request_body = RollbackRequest,
    params(("name" = String, Path)),
    responses((status = 204), (status = 404, body = ErrorBody), (status = 422, body = ErrorBody),
        (status = 502, body = ErrorBody)))]
pub async fn rollback(
    State(state): State<ApiState>,
    Path(name): Path<String>,
    Json(request): Json<RollbackRequest>,
) -> NoContent {
    detached(async move { state.rollbacks.rollback(&name, &request.commit).await }).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(post, path = "/api/v1/services/{name}/resume",
    params(("name" = String, Path)),
    responses((status = 204), (status = 404, body = ErrorBody), (status = 502, body = ErrorBody)))]
pub async fn resume(State(state): State<ApiState>, Path(name): Path<String>) -> NoContent {
    detached(async move { state.rollbacks.resume(&name).await }).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(get, path = "/api/v1/services/{name}/containers",
    params(("name" = String, Path)), responses((status = 200, body = Vec<ContainerDto>)))]
pub async fn containers(
    State(state): State<ApiState>,
    Path(name): Path<String>,
) -> Response<Vec<ContainerDto>> {
    Ok(each(state.inspector.containers(&name).await?))
}

#[utoipa::path(get, path = "/api/v1/services/{name}/files",
    params(("name" = String, Path)), responses((status = 200, body = BTreeMap<String, String>)))]
pub async fn files(
    State(state): State<ApiState>,
    Path(name): Path<String>,
) -> Response<BTreeMap<String, String>> {
    Ok(Json(state.inspector.files(&name).await?))
}

#[utoipa::path(get, path = "/api/v1/services/{name}/secrets",
    params(("name" = String, Path)), responses((status = 200, body = Vec<SecretDto>)))]
pub async fn secrets(
    State(state): State<ApiState>,
    Path(name): Path<String>,
) -> Response<Vec<SecretDto>> {
    Ok(each(state.inspector.audit_secrets(&name).await?))
}

#[utoipa::path(get, path = "/api/v1/services/{name}/secrets/files",
    params(("name" = String, Path)), responses((status = 200, body = Vec<SecretFileDto>)))]
pub async fn secret_files(
    State(state): State<ApiState>,
    Path(name): Path<String>,
) -> Response<Vec<SecretFileDto>> {
    Ok(each(state.inspector.audit_secret_files(&name).await?))
}

#[utoipa::path(get, path = "/api/v1/services/{name}/deploys",
    params(("name" = String, Path)),
    responses((status = 200, body = Vec<DeployDto>), (status = 404, body = ErrorBody)))]
pub async fn deploys(
    State(state): State<ApiState>,
    Path(name): Path<String>,
) -> Response<Vec<DeployDto>> {
    Ok(each(state.deploy_log.recent(&name).await?))
}

/// The compose file in Git against the one last deployed. Placeholders stay
/// as written, so no secret value appears.
#[utoipa::path(get, path = "/api/v1/services/{name}/diff",
    params(("name" = String, Path)),
    responses((status = 200, body = DiffDto), (status = 404, body = ErrorBody)))]
pub async fn diff(State(state): State<ApiState>, Path(name): Path<String>) -> Response<DiffDto> {
    Ok(Json(state.deploy_log.diff(&name).await?.into()))
}

#[utoipa::path(get, path = "/api/v1/services/{name}/backups",
    params(("name" = String, Path)), responses((status = 200, body = Vec<BackupDto>)))]
pub async fn backups(
    State(state): State<ApiState>,
    Path(name): Path<String>,
) -> Response<Vec<BackupDto>> {
    Ok(each(state.backups.list(&name).await?))
}

#[utoipa::path(delete, path = "/api/v1/services/{name}/backups/{backup}",
    params(("name" = String, Path), ("backup" = String, Path)),
    responses((status = 204), (status = 422, body = ErrorBody)))]
pub async fn delete_backup(
    State(state): State<ApiState>,
    Path((name, backup)): Path<(String, String)>,
) -> NoContent {
    detached(async move { state.backups.delete(&name, &backup).await }).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(get, path = "/api/v1/services/{name}/actions",
    params(("name" = String, Path)),
    responses((status = 200, body = Vec<ActionDto>), (status = 404, body = ErrorBody),
        (status = 422, body = ErrorBody)))]
pub async fn actions(
    State(state): State<ApiState>,
    Path(name): Path<String>,
) -> Response<Vec<ActionDto>> {
    Ok(each(state.actions.list(&name).await?))
}

#[utoipa::path(get, path = "/api/v1/services/{name}/actions/runs",
    params(("name" = String, Path)),
    responses((status = 200, body = Vec<ActionRunDto>), (status = 404, body = ErrorBody)))]
pub async fn action_runs(
    State(state): State<ApiState>,
    Path(name): Path<String>,
) -> Response<Vec<ActionRunDto>> {
    Ok(each(state.actions.history(&name).await?))
}

/// Runs the action of that name from the service's `actions.yml`. A command
/// that fails is a 200 with the outcome `failed`.
#[utoipa::path(post, path = "/api/v1/services/{name}/actions/{action}",
    params(("name" = String, Path), ("action" = String, Path)),
    responses((status = 200, body = ActionRunDto), (status = 404, body = ErrorBody),
        (status = 422, body = ErrorBody)))]
pub async fn run_action(
    State(state): State<ApiState>,
    Path((name, action)): Path<(String, String)>,
) -> Response<ActionRunDto> {
    let run = detached(async move { state.actions.run(&name, &action).await }).await?;
    Ok(Json(run.into()))
}

#[utoipa::path(post, path = "/api/v1/containers/{id}/{action}",
    params(("id" = String, Path), ("action" = String, Path, description = "start, stop or restart")),
    responses((status = 204), (status = 404, body = ErrorBody)))]
pub async fn container_action(
    State(state): State<ApiState>,
    Path((id, action)): Path<(String, String)>,
) -> NoContent {
    let action = match action.as_str() {
        "start" => ContainerAction::Start,
        "stop" => ContainerAction::Stop,
        "restart" => ContainerAction::Restart,
        other => return Err(ApiError::not_found(format!("Unknown action: {other}"))),
    };
    detached(async move { state.operator.act(&id, action).await }).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(get, path = "/api/v1/system/usage", responses((status = 200, body = DiskUsageDto)))]
pub async fn disk_usage(State(state): State<ApiState>) -> Response<DiskUsageDto> {
    Ok(Json(state.system.disk_usage().await?.into()))
}

#[utoipa::path(post, path = "/api/v1/system/prune", request_body = PruneRequest,
    responses((status = 200, body = PruneDto), (status = 502, body = ErrorBody)))]
pub async fn prune(
    State(state): State<ApiState>,
    request: Option<Json<PruneRequest>>,
) -> Response<PruneDto> {
    let include_volumes = request.map(|Json(r)| r.include_volumes).unwrap_or_default();
    // Not while a deploy runs, and no deploy starts meanwhile.
    let report = detached(async move {
        let system = state.system.clone();
        state
            .deployer
            .exclusive(async move { system.prune(include_volumes).await })
            .await
    })
    .await?;
    Ok(Json(report.into()))
}
