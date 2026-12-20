use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use git_compose_adapters::notify::{Fanout, Format, Webhook};
use git_compose_application::ports::Notifier;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// Serves one request with `status` and returns it, headers and body.
async fn receive(status: &str) -> (String, tokio::task::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let status = status.to_string();
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut request = Vec::new();
        let mut buffer = [0; 1024];
        loop {
            let read = socket.read(&mut buffer).await.unwrap();
            request.extend_from_slice(&buffer[..read]);
            let text = String::from_utf8_lossy(&request);
            if let Some((head, body)) = text.split_once("\r\n\r\n") {
                let length = head
                    .lines()
                    .find_map(|l| {
                        l.to_ascii_lowercase()
                            .strip_prefix("content-length: ")
                            .map(str::to_string)
                    })
                    .and_then(|n| n.trim().parse::<usize>().ok())
                    .unwrap_or(0);
                if body.len() >= length {
                    break;
                }
            }
        }
        socket
            .write_all(
                format!("HTTP/1.1 {status}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n")
                    .as_bytes(),
            )
            .await
            .unwrap();
        String::from_utf8(request).unwrap()
    });
    (base, server)
}

#[tokio::test]
async fn json_carries_the_event_and_the_message() {
    let (base, server) = receive("200 OK").await;
    Webhook::new(format!("{base}/hook"), Format::Json)
        .failure("broke")
        .await;
    let request = server.await.unwrap();
    assert!(request.starts_with("POST /hook"), "{request}");
    assert!(request.contains(r#""event":"failure""#), "{request}");
    assert!(request.contains(r#""message":"broke""#), "{request}");
}

#[tokio::test]
async fn slack_gets_text_with_markup_escaped() {
    let (base, server) = receive("200 OK").await;
    Webhook::new(base, Format::Slack).success("a <b> & c").await;
    let request = server.await.unwrap();
    assert!(
        request.contains(r#""text":"✅ *GitOps Agent*\n\na &lt;b&gt; &amp; c""#),
        "{request}"
    );
}

#[tokio::test]
async fn discord_gets_content_and_pings_nobody() {
    let (base, server) = receive("204 No Content").await;
    Webhook::new(base, Format::Discord)
        .success("@everyone hi")
        .await;
    let request = server.await.unwrap();
    assert!(
        request.contains(r#""content":"✅ **GitOps Agent**\n\n@everyone hi""#),
        "{request}"
    );
    assert!(
        request.contains(r#""allowed_mentions":{"parse":[]}"#),
        "{request}"
    );
}

#[tokio::test]
async fn ntfy_gets_the_message_as_the_body_and_a_high_priority_for_failures() {
    let (base, server) = receive("200 OK").await;
    Webhook::new(format!("{base}/topic"), Format::Ntfy)
        .failure("broke")
        .await;
    let request = server.await.unwrap().to_ascii_lowercase();
    assert!(request.starts_with("post /topic"), "{request}");
    assert!(request.contains("priority: high"), "{request}");
    assert!(request.contains("title: gitops agent"), "{request}");
    assert!(request.ends_with("\r\n\r\nbroke"), "{request}");
}

#[tokio::test]
async fn gotify_gets_a_title_message_and_priority() {
    let (base, server) = receive("200 OK").await;
    Webhook::new(format!("{base}/message?token=T"), Format::Gotify)
        .success("ok")
        .await;
    let request = server.await.unwrap();
    assert!(request.starts_with("POST /message?token=T"), "{request}");
    assert!(
        request.contains(r#""message":"ok""#) && request.contains(r#""priority":5"#),
        "{request}"
    );
}

#[tokio::test]
async fn a_rejection_or_an_unreachable_receiver_does_not_fail_the_caller() {
    let (base, server) = receive("500 Internal Server Error").await;
    Webhook::new(base, Format::Json).success("x").await;
    server.await.unwrap();
    // Nothing listens here.
    Webhook::new("http://127.0.0.1:1/".into(), Format::Json)
        .success("x")
        .await;
}

#[test]
fn formats_are_read_by_name_and_unknown_ones_refused() {
    assert_eq!("Slack".parse::<Format>(), Ok(Format::Slack));
    assert_eq!("ntfy".parse::<Format>(), Ok(Format::Ntfy));
    assert!(
        "teams"
            .parse::<Format>()
            .unwrap_err()
            .contains("json, slack")
    );
}

#[derive(Default)]
struct Recorder(Mutex<Vec<String>>);

#[async_trait]
impl Notifier for Recorder {
    async fn success(&self, message: &str) {
        self.0.lock().unwrap().push(format!("ok {message}"));
    }
    async fn failure(&self, message: &str) {
        self.0.lock().unwrap().push(format!("bad {message}"));
    }
}

#[tokio::test]
async fn fanout_reaches_every_channel() {
    let (a, b) = (Arc::new(Recorder::default()), Arc::new(Recorder::default()));
    let all = Fanout(vec![a.clone(), b.clone()]);
    all.success("one").await;
    all.failure("two").await;
    for r in [a, b] {
        assert_eq!(*r.0.lock().unwrap(), ["ok one", "bad two"]);
    }
}
