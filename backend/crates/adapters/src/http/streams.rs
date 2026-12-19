//! WebSockets. Each ends as soon as either side stops.

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, State};
use axum::response::Response;
use futures::stream::BoxStream;
use futures::{Stream, StreamExt};
use git_compose_application::error::Result;

use axum::http::HeaderMap;

use super::ApiState;
use super::auth::session_id;
use super::dto::StatsDto;

const UNAVAILABLE: &str = "Error: Could not connect to container logs.\r\n";

/// Forwards `messages` until they end or the client leaves. The receive half
/// is watched so that a quiet stream is not kept open for nobody.
///
/// It also ends, with a close message, when `ended` resolves: the session that
/// opened the stream was signed out or expired.
async fn forward(
    mut socket: WebSocket,
    mut messages: impl Stream<Item = String> + Unpin,
    ended: impl std::future::Future<Output = ()>,
) {
    tokio::pin!(ended);
    loop {
        tokio::select! {
            () = &mut ended => break,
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

/// The session of the request, to watch it for as long as the stream lasts.
fn session_of(headers: &HeaderMap) -> String {
    session_id(headers).unwrap_or_default().to_string()
}

pub async fn logs(
    State(state): State<ApiState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Response {
    let session = session_of(&headers);
    upgrade.on_upgrade(move |socket| async move {
        let ended = state.sessions.closed(&session);
        match state.streams.logs(&id).await {
            Ok(stream) => forward(socket, until_error(stream), ended).await,
            Err(error) => {
                tracing::warn!(%error, container = %id, "no log stream");
                forward(
                    socket,
                    futures::stream::iter([UNAVAILABLE.to_string()]),
                    ended,
                )
                .await;
            }
        }
    })
}

pub async fn stats(
    State(state): State<ApiState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Response {
    let session = session_of(&headers);
    upgrade.on_upgrade(move |socket| async move {
        let ended = state.sessions.closed(&session);
        match state.streams.stats(&id).await {
            Ok(stream) => {
                let messages = until_error(stream).filter_map(|s| {
                    std::future::ready(serde_json::to_string(&StatsDto::from(s)).ok())
                });
                forward(socket, messages, ended).await;
            }
            Err(error) => {
                tracing::warn!(%error, container = %id, "no stats stream");
                forward(socket, futures::stream::empty(), ended).await;
            }
        }
    })
}
