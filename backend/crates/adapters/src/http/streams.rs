//! WebSockets. Each ends as soon as either side stops.

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, State};
use axum::response::Response;
use futures::stream::BoxStream;
use futures::{Stream, StreamExt};
use git_compose_application::error::Result;

use super::ApiState;
use super::dto::StatsDto;

const UNAVAILABLE: &str = "Error: Could not connect to container logs.\r\n";

/// Forwards `messages` until they end or the client leaves. The receive half
/// is watched so that a quiet stream is not kept open for nobody.
async fn forward(mut socket: WebSocket, mut messages: impl Stream<Item = String> + Unpin) {
    loop {
        tokio::select! {
            next = messages.next() => match next {
                Some(text) => {
                    if socket.send(Message::Text(text.into())).await.is_err() {
                        return;
                    }
                }
                None => break,
            },
            incoming = socket.recv() => match incoming {
                Some(Ok(Message::Close(_))) => {
                    // Reading on flushes the reply to the client's close.
                    while let Some(Ok(_)) = socket.recv().await {}
                    return;
                }
                Some(Ok(_)) => {}
                _ => return,
            }
        }
    }
    let _ = socket.send(Message::Close(None)).await;
}

fn until_error<T: Send + 'static>(
    stream: BoxStream<'static, Result<T>>,
) -> impl Stream<Item = T> + Unpin {
    stream
        .take_while(|item| {
            if let Err(error) = item {
                tracing::warn!(%error, "container stream ended");
            }
            std::future::ready(item.is_ok())
        })
        .filter_map(|item| std::future::ready(item.ok()))
        .boxed()
}

pub async fn logs(
    State(state): State<ApiState>,
    Path(id): Path<String>,
    upgrade: WebSocketUpgrade,
) -> Response {
    upgrade.on_upgrade(move |socket| async move {
        match state.streams.logs(&id).await {
            Ok(stream) => forward(socket, until_error(stream)).await,
            Err(error) => {
                tracing::warn!(%error, container = %id, "no log stream");
                forward(socket, futures::stream::iter([UNAVAILABLE.to_string()])).await;
            }
        }
    })
}

pub async fn stats(
    State(state): State<ApiState>,
    Path(id): Path<String>,
    upgrade: WebSocketUpgrade,
) -> Response {
    upgrade.on_upgrade(move |socket| async move {
        match state.streams.stats(&id).await {
            Ok(stream) => {
                let messages = until_error(stream).filter_map(|s| {
                    std::future::ready(serde_json::to_string(&StatsDto::from(s)).ok())
                });
                forward(socket, messages).await;
            }
            Err(error) => {
                tracing::warn!(%error, container = %id, "no stats stream");
                forward(socket, futures::stream::empty()).await;
            }
        }
    })
}
