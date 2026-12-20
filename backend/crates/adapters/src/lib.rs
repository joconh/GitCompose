//! Inbound (HTTP/WebSocket) and outbound (Docker, Git, CLI) adapters.

pub mod bitwarden;
pub mod catalog;
pub mod clock;
pub mod compose;
pub mod docker;
pub mod git;
pub mod http;
pub mod notify;
pub mod password;
pub mod shell;
pub mod sops;
pub mod store;
pub mod telegram;

use std::fmt::Display;

use git_compose_application::error::Error;

/// A failure of an external system.
fn external(error: impl Display) -> Error {
    Error::External(error.to_string())
}

/// Runs blocking work away from the async executor.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> git_compose_application::error::Result<T> + Send + 'static,
) -> git_compose_application::error::Result<T> {
    tokio::task::spawn_blocking(work).await.map_err(external)?
}
