//! What happens between the first stop signal and the exit.

use std::future::Future;

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Everything that was running has finished.
    Drained,
    /// Told twice to stop.
    Forced,
}

/// Waits for `stop`, then for `drain` unless `again` cuts it short.
pub async fn shutdown(
    stop: impl Future<Output = ()>,
    again: impl Future<Output = ()>,
    drain: impl Future<Output = ()>,
) -> Outcome {
    stop.await;
    tracing::info!("stopping; waiting for running deploys to finish");
    tokio::select! {
        biased;
        () = drain => Outcome::Drained,
        () = again => Outcome::Forced,
    }
}

#[cfg(test)]
mod tests {
    use std::future::{pending, ready};
    use std::time::Duration;

    use super::*;

    #[tokio::test]
    async fn runs_until_asked_to_stop() {
        let stop = shutdown(pending(), pending(), ready(()));
        assert!(
            tokio::time::timeout(Duration::from_millis(20), stop)
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn waits_for_running_work_after_a_stop_signal() {
        let stop = shutdown(ready(()), pending(), pending());
        assert!(
            tokio::time::timeout(Duration::from_millis(20), stop)
                .await
                .is_err()
        );
        assert_eq!(
            shutdown(ready(()), pending(), ready(())).await,
            Outcome::Drained
        );
    }

    #[tokio::test]
    async fn a_second_signal_gives_up_waiting() {
        assert_eq!(
            shutdown(ready(()), ready(()), pending()).await,
            Outcome::Forced
        );
    }
}
