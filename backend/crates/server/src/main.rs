//! Composition root: the only place that knows which adapters are in use.

mod config;
mod shutdown;

use std::io::IsTerminal;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use git_compose_adapters::bitwarden::BitwardenCli;
use git_compose_adapters::catalog::FileCatalog;
use git_compose_adapters::clock::SystemClock;
use git_compose_adapters::compose::ComposeCli;
use git_compose_adapters::docker::DockerEngine;
use git_compose_adapters::git::{GitConfig, LibGit};
use git_compose_adapters::http::{ApiState, AuthConfig, openapi, router};
use git_compose_adapters::store::SqliteStore;
use git_compose_adapters::telegram::{TELEGRAM_API, Telegram};
use git_compose_application::{
    Backups, DeployDeps, DeployLog, Deployer, Inspector, MigrationDeps, Migrator, SyncStatuses,
    Synchronizer,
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
}

fn build(config: Config) -> Result<App, Box<dyn std::error::Error>> {
    let docker = Arc::new(DockerEngine::connect()?);
    let catalog = Arc::new(FileCatalog::new(&config.work_dir));
    let secrets = Arc::new(BitwardenCli::new(config.bitwarden));
    let notifier = Arc::new(Telegram::new(
        config.telegram_token,
        config.telegram_chat,
        TELEGRAM_API.into(),
    ));
    let clock = Arc::new(SystemClock);
    let store = Arc::new(SqliteStore::open(
        &config.state_dir.join("state.db"),
        DEPLOYS_KEPT,
    )?);
    let git = Arc::new(LibGit::new(GitConfig {
        url: config.repo_url,
        work_dir: config.work_dir,
        ssh_key: config.ssh_key,
        known_hosts: config.known_hosts,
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
    let deployer = Arc::new(Deployer::new(DeployDeps {
        catalog: catalog.clone(),
        compose: Arc::new(ComposeCli::new("docker")),
        secrets: secrets.clone(),
        notifier: notifier.clone(),
        migrator,
        git: git.clone(),
        history: store.clone(),
        deployed: store.clone(),
        retries: store.clone(),
        clock: clock.clone(),
    }));
    let synchronizer = Arc::new(Synchronizer::new(
        git.clone(),
        catalog.clone(),
        deployer.clone(),
        notifier,
        clock.clone(),
        store.clone(),
    ));
    let mut state = ApiState::new(
        synchronizer.clone(),
        deployer.clone(),
        Arc::new(Inspector::new(
            catalog.clone(),
            docker.clone(),
            secrets,
            clock.clone(),
        )),
        Arc::new(SyncStatuses::new(
            catalog.clone(),
            docker.clone(),
            git,
            store.clone(),
            store.clone(),
            deployer.clone(),
            clock,
        )),
        Arc::new(DeployLog::new(
            catalog.clone(),
            store.clone(),
            store.clone(),
        )),
        Arc::new(Backups::new(catalog, docker.clone(), docker.clone())),
        docker.clone(),
        docker.clone(),
        docker,
        AuthConfig {
            admin_token: config.admin_token,
            secure_cookie: config.secure_cookie,
            failure_delay: Duration::from_secs(1),
        },
    );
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
    })
}

async fn poll(synchronizer: Arc<Synchronizer>, interval: Duration) {
    loop {
        if let Err(error) = synchronizer.run().await {
            tracing::error!(%error, "sync failed");
        }
        wait(&synchronizer, interval).await;
    }
}

/// Sleeps for `interval`, waking early to run the retries as they fall due.
/// Those left over from before a restart run right after the first sync.
async fn wait(synchronizer: &Synchronizer, interval: Duration) {
    // A retry that stays due, for example when the database fails, must not
    // turn this into a busy loop.
    const SHORTEST: Duration = Duration::from_secs(1);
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
        let step = next.unwrap_or(left).clamp(SHORTEST, left.max(SHORTEST));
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

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args().nth(1).as_deref() == Some("openapi") {
        println!("{}", serde_json::to_string_pretty(&openapi())?);
        return Ok(());
    }
    // A missing .env file is normal.
    let _ = dotenvy::dotenv();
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
        tokio::spawn(poll(app.synchronizer, interval));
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
