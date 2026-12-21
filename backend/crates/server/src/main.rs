//! Composition root: the only place that knows which adapters are in use.

mod config;
mod shutdown;

use std::io::IsTerminal;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use git_compose_adapters::bitwarden::BitwardenCli;
use git_compose_adapters::catalog::FileCatalog;
use git_compose_adapters::clock::SystemClock;
use git_compose_adapters::compose::ComposeCli;
use git_compose_adapters::docker::DockerEngine;
use git_compose_adapters::git::{GitConfig, LibGit};
use git_compose_adapters::http::{ApiState, AuthConfig, SESSION_TTL, openapi, router};
use git_compose_adapters::notify::{Fanout, Webhook};
use git_compose_adapters::password::Argon2Hasher;
use git_compose_adapters::shell::ShellRunner;
use git_compose_adapters::sops::SopsFiles;
use git_compose_adapters::store::SqliteStore;
use git_compose_adapters::telegram::{TELEGRAM_API, Telegram};
use git_compose_application::ports::Notifier;
use git_compose_application::{
    ActionRunner, Audit, Backups, ContainerOperator, DeployDeps, DeployLog, Deployer, Healer,
    ImageUpdates, Inspector, MigrationDeps, Migrator, Pruner, Rollbacks, SyncStatuses,
    Synchronizer, Users,
};
use tokio::signal::unix::{Signal, SignalKind, signal};
use tower_http::services::{ServeDir, ServeFile};
use tracing_subscriber::EnvFilter;

use config::Config;
use shutdown::{Outcome, shutdown};

/// Deploys kept per service in the history.
const DEPLOYS_KEPT: usize = 50;

struct App {
    router: Router,
    synchronizer: Arc<Synchronizer>,
    deployer: Arc<Deployer>,
    healer: Arc<Healer>,
    pruner: Arc<Pruner>,
}

fn build(config: Config) -> Result<App, Box<dyn std::error::Error>> {
    let docker = Arc::new(DockerEngine::connect()?);
    let catalog = Arc::new(FileCatalog::new(&config.work_dir));
    let secrets = Arc::new(BitwardenCli::new(config.bitwarden));
    let mut channels: Vec<Arc<dyn Notifier>> = vec![Arc::new(Telegram::new(
        config.telegram_token,
        config.telegram_chat,
        TELEGRAM_API.into(),
    ))];
    if let Some(url) = config.notify_url {
        channels.push(Arc::new(Webhook::new(url, config.notify_format)));
    }
    let notifier = Arc::new(Fanout(channels));
    let clock = Arc::new(SystemClock);
    let store = Arc::new(SqliteStore::open(
        &config.state_dir.join("state.db"),
        DEPLOYS_KEPT,
    )?);
    let git = Arc::new(LibGit::new(GitConfig {
        url: config.repo_url,
        work_dir: config.work_dir.clone(),
        ssh_key: config.ssh_key,
        known_hosts: config.known_hosts,
        https_token: config.git_token,
        https_user: config.git_user,
        follow_force_pushes: config.git_follow_force_pushes,
    }));

    let migrator = Migrator::new(MigrationDeps {
        catalog: catalog.clone(),
        containers: docker.clone(),
        control: docker.clone(),
        workbench: docker.clone(),
        directories: docker.clone(),
        secrets: secrets.clone(),
        notifier: notifier.clone(),
        clock: clock.clone(),
    });
    let compose = Arc::new(ComposeCli::new("docker"));
    let secret_files = Arc::new(SopsFiles::new(config.work_dir.clone(), "sops"));
    let deployer = Arc::new(Deployer::new(DeployDeps {
        catalog: catalog.clone(),
        compose: compose.clone(),
        secrets: secrets.clone(),
        files: secret_files.clone(),
        notifier: notifier.clone(),
        migrator,
        git: git.clone(),
        history: store.clone(),
        deployed: store.clone(),
        retries: store.clone(),
        pauses: store.clone(),
        clock: clock.clone(),
    }));
    let synchronizer = Arc::new(Synchronizer::new(
        git.clone(),
        catalog.clone(),
        deployer.clone(),
        notifier.clone(),
        clock.clone(),
        store.clone(),
        store.clone(),
    ));
    let statuses = Arc::new(SyncStatuses::new(
        catalog.clone(),
        docker.clone(),
        git.clone(),
        store.clone(),
        store.clone(),
        store.clone(),
        store.clone(),
        deployer.clone(),
        clock.clone(),
    ));
    let pruner = Arc::new(Pruner::new(
        git.clone(),
        catalog.clone(),
        compose.clone(),
        store.clone(),
        store.clone(),
        notifier.clone(),
    ));
    let healer = Arc::new(Healer::new(
        statuses.clone(),
        catalog.clone(),
        docker.clone(),
        store.clone(),
        deployer.clone(),
        notifier.clone(),
    ));
    let catalog_for_images = catalog.clone();
    let actions = Arc::new(ActionRunner::new(
        catalog.clone(),
        Arc::new(ShellRunner::new(&config.work_dir)),
        store.clone(),
        clock.clone(),
    ));
    let users = Arc::new(Users::new(
        store.clone(),
        Arc::new(Argon2Hasher),
        clock.clone(),
    ));
    let audit = Arc::new(Audit::new(store.clone(), clock.clone()));
    let mut state = ApiState::new(
        synchronizer.clone(),
        deployer.clone(),
        Arc::new(Inspector::new(
            catalog.clone(),
            docker.clone(),
            secrets,
            secret_files,
            clock.clone(),
        )),
        statuses,
        Arc::new(DeployLog::new(
            catalog.clone(),
            store.clone(),
            store.clone(),
        )),
        Arc::new(Backups::new(
            catalog.clone(),
            docker.clone(),
            docker.clone(),
        )),
        Arc::new(Rollbacks::new(
            git.clone(),
            catalog,
            store.clone(),
            store.clone(),
            deployer.clone(),
            clock.clone(),
            config.state_dir.join("rollback").to_string_lossy(),
        )),
        Arc::new(ImageUpdates::new(catalog_for_images, docker.clone(), clock)),
        Arc::new(ContainerOperator::new(docker.clone(), store.clone())),
        actions,
        docker.clone(),
        docker,
        AuthConfig {
            admin_token: config.admin_token,
            secure_cookie: config.secure_cookie,
            failure_delay: Duration::from_secs(1),
            session_ttl: SESSION_TTL,
        },
    );
    state = state.with_users(users, audit);
    if let Some(oidc) = config.oidc {
        tracing::info!(provider = %oidc.name, "sign-in through OIDC is on");
        state = state.with_oidc(oidc);
    }
    if !config.password_login {
        state = state.without_password_login();
    }
    if let Some(token) = &config.metrics_token {
        state = state.with_metrics(token);
        tracing::info!("metrics are on at /api/v1/metrics");
    }
    if let Some(secret) = &config.webhook_secret {
        state = state.with_webhook(secret);
        tracing::info!("the push webhook is on at /api/v1/webhook");
    }
    let api = router(state);
    // Unknown paths get the dashboard, which routes them itself.
    let index = ServeFile::new(config.static_dir.join("index.html"));
    let dashboard = ServeDir::new(&config.static_dir).fallback(index);

    Ok(App {
        router: api.fallback_service(dashboard),
        synchronizer,
        deployer,
        healer,
        pruner,
    })
}

/// Runs the task `make` builds again whenever it panics, after `pause`. Without
/// it a panic would end the polling for good while the health check kept
/// answering. A task that returns, or is cancelled, is not restarted.
async fn supervise<F, Fut>(name: &'static str, pause: Duration, mut make: F)
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    loop {
        match tokio::spawn(make()).await {
            Err(error) if error.is_panic() => {
                tracing::error!(task = name, "the task panicked; starting it again");
                tokio::time::sleep(pause).await;
            }
            _ => return,
        }
    }
}

async fn poll(
    synchronizer: Arc<Synchronizer>,
    pruner: Arc<Pruner>,
    healer: Arc<Healer>,
    interval: Duration,
) {
    loop {
        if let Err(error) = synchronizer.run().await {
            tracing::error!(%error, "sync failed");
        }
        if let Err(error) = pruner.prune().await {
            tracing::error!(%error, "prune failed");
        }
        if let Err(error) = healer.heal().await {
            tracing::error!(%error, "self-heal failed");
        }
        wait(&synchronizer, interval).await;
    }
}

/// A retry that stays due, for example when the database fails, must not turn
/// the wait into a busy loop.
const SHORTEST_STEP: Duration = Duration::from_secs(1);

/// How often the queue is looked at when no retry is known. A deploy that fails
/// outside the loop, from a manual deploy, Force Sync or a webhook, queues one
/// that the loop would otherwise not see until the next poll.
const IDLE_STEP: Duration = Duration::from_secs(5);

/// How long to sleep next, given the time to the next retry (if one is known)
/// and what is left of the poll interval.
fn next_step(until_retry: Option<Duration>, left: Duration) -> Duration {
    until_retry
        .unwrap_or(IDLE_STEP)
        .clamp(SHORTEST_STEP, left.max(SHORTEST_STEP))
}

/// Sleeps for `interval`, waking early to run the retries as they fall due.
/// Those left over from before a restart run right after the first sync.
async fn wait(synchronizer: &Synchronizer, interval: Duration) {
    let mut left = interval;
    while !left.is_zero() {
        if let Err(error) = synchronizer.retry_due().await {
            tracing::error!(%error, "retrying failed");
        }
        let next = synchronizer
            .until_next_retry()
            .await
            .unwrap_or_else(|error| {
                tracing::error!(%error, "could not read the retry queue");
                None
            });
        let step = next_step(next, left);
        tokio::time::sleep(step).await;
        left = left.saturating_sub(step);
    }
}

/// SIGTERM or Ctrl-C. Each call to the result waits for the next one.
struct StopSignals(Signal, Signal);

impl StopSignals {
    fn listen() -> std::io::Result<Self> {
        Ok(Self(
            signal(SignalKind::terminate())?,
            signal(SignalKind::interrupt())?,
        ))
    }

    async fn next(&mut self) {
        tokio::select! {
            _ = self.0.recv() => {}
            _ = self.1.recv() => {}
        }
    }
}

/// `git-compose-server backup <file>`: copies the state database to a new file.
/// It reads the same `STATE_DIR` and `WORK_DIR` as the agent, so run it in the
/// agent's container: `docker exec <container> git-compose-server backup /data/state-backup.db`.
fn backup(target: Option<String>) -> Result<(), Box<dyn std::error::Error>> {
    let target = target.ok_or("usage: git-compose-server backup <new file>")?;
    let variable = |name: &str| std::env::var(name).ok().filter(|v| !v.trim().is_empty());
    let work_dir = variable("WORK_DIR").map_or_else(|| "/data".into(), PathBuf::from);
    let state_dir =
        variable("STATE_DIR").map_or_else(|| work_dir.join(".git-compose"), PathBuf::from);
    let source = state_dir.join("state.db");
    SqliteStore::backup(&source, std::path::Path::new(&target)).map_err(|e| e.to_string())?;
    println!("copied {} to {target}", source.display());
    Ok(())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args().nth(1).as_deref() == Some("openapi") {
        println!("{}", serde_json::to_string_pretty(&openapi())?);
        return Ok(());
    }
    // A missing .env file is normal.
    let _ = dotenvy::dotenv();
    if std::env::args().nth(1).as_deref() == Some("backup") {
        return backup(std::env::args().nth(2));
    }
    tracing_subscriber::fmt()
        .with_ansi(std::io::stdout().is_terminal())
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let config = Config::from_vars(|name| std::env::var(name).ok())?;
    let (port, interval, has_repo) = (config.port, config.poll_interval, config.repo_url.is_some());
    let app = build(config)?;
    if has_repo {
        let (synchronizer, pruner, healer) = (app.synchronizer, app.pruner, app.healer);
        tokio::spawn(supervise("poll", Duration::from_secs(10), move || {
            poll(
                synchronizer.clone(),
                pruner.clone(),
                healer.clone(),
                interval,
            )
        }));
    } else {
        tracing::warn!("GIT_REPO_URL is not set; polling is off");
    }

    let listener = tokio::net::TcpListener::bind(("0.0.0.0", port)).await?;
    tracing::info!(port, "listening");
    let mut first = StopSignals::listen()?;
    let mut second = StopSignals::listen()?;
    let stop = shutdown(
        first.next(),
        async {
            // Both listeners see the first signal; the one after it counts.
            second.next().await;
            second.next().await;
        },
        app.deployer.shutdown(),
    );
    // The API stays up while draining. It is dropped rather than shut down
    // gracefully, because open log streams would never let it finish.
    tokio::select! {
        result = axum::serve(listener, app.router) => result?,
        outcome = stop => if outcome == Outcome::Forced {
            tracing::warn!("forced to stop; a deploy or migration may be incomplete");
        },
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn secs(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    #[tokio::test]
    async fn a_task_that_panics_is_started_again() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let starts = Arc::new(AtomicUsize::new(0));
        let counted = starts.clone();
        supervise("test", Duration::from_millis(1), move || {
            let n = counted.fetch_add(1, Ordering::SeqCst);
            async move {
                if n < 2 {
                    panic!("boom");
                }
            }
        })
        .await;
        assert_eq!(starts.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn with_no_retry_known_it_looks_again_soon_not_after_the_whole_interval() {
        // A retry queued meanwhile, by a deploy from outside the loop, is seen.
        assert_eq!(next_step(None, secs(300)), IDLE_STEP);
        assert!(next_step(None, secs(300)) < secs(10));
    }

    #[test]
    fn a_known_retry_is_waited_for_exactly() {
        assert_eq!(next_step(Some(secs(3)), secs(300)), secs(3));
        assert_eq!(next_step(Some(secs(60)), secs(300)), secs(60));
    }

    #[test]
    fn a_retry_that_is_due_or_stays_due_never_spins() {
        assert_eq!(next_step(Some(Duration::ZERO), secs(300)), SHORTEST_STEP);
        assert_eq!(
            next_step(Some(Duration::from_millis(10)), secs(300)),
            SHORTEST_STEP
        );
    }

    #[test]
    fn it_never_sleeps_past_the_poll_interval() {
        assert_eq!(next_step(Some(secs(900)), secs(40)), secs(40));
        assert_eq!(next_step(None, secs(2)), secs(2));
        assert_eq!(next_step(None, Duration::ZERO), SHORTEST_STEP);
    }
}
