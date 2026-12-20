//! Notifications to a URL: Slack, Discord, ntfy, Gotify, or any JSON receiver.

use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use git_compose_application::ports::Notifier;
use serde_json::{Value, json};

const TITLE: &str = "GitOps Agent";
/// Discord refuses longer messages.
const MAX_CHARS: usize = 1900;

/// The shape of the request a receiver expects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// `{"event", "message", "text"}`, for a receiver of your own.
    Json,
    Slack,
    Discord,
    /// The message as the body, the rest in headers.
    Ntfy,
    Gotify,
}

impl FromStr for Format {
    type Err = String;

    fn from_str(name: &str) -> Result<Self, String> {
        match name.to_ascii_lowercase().as_str() {
            "json" => Ok(Self::Json),
            "slack" => Ok(Self::Slack),
            "discord" => Ok(Self::Discord),
            "ntfy" => Ok(Self::Ntfy),
            "gotify" => Ok(Self::Gotify),
            other => Err(format!(
                "unknown notification format `{other}`; use json, slack, discord, ntfy or gotify"
            )),
        }
    }
}

pub struct Webhook {
    url: String,
    format: Format,
    http: reqwest::Client,
}

impl Webhook {
    pub fn new(url: String, format: Format) -> Self {
        Self {
            url,
            format,
            http: reqwest::Client::new(),
        }
    }

    async fn send(&self, ok: bool, message: &str) {
        let message: String = message.chars().take(MAX_CHARS).collect();
        let icon = if ok { "✅" } else { "❌" };
        let request = self.http.post(&self.url).timeout(Duration::from_secs(5));
        let request = match self.format {
            Format::Json => request.json(&json!({
                "event": if ok { "success" } else { "failure" },
                "message": message,
                "text": format!("{icon} {TITLE}\n\n{message}"),
            })),
            Format::Slack => request.json(&json!({
                "text": format!("{icon} *{TITLE}*\n\n{}", slack_escape(&message)),
            })),
            Format::Discord => request.json(&discord_body(icon, &message)),
            Format::Ntfy => request
                .header("Title", TITLE)
                .header("Priority", if ok { "default" } else { "high" })
                .header("Tags", if ok { "white_check_mark" } else { "x" })
                .body(message),
            Format::Gotify => request.json(&json!({
                "title": TITLE,
                "message": message,
                "priority": if ok { 5 } else { 8 },
            })),
        };
        // The URL may carry a token, so it is stripped before logging.
        match request.send().await {
            Ok(response) if !response.status().is_success() => {
                tracing::warn!(status = %response.status(), "the notification URL rejected a message")
            }
            Ok(_) => {}
            Err(error) => {
                tracing::warn!(error = %error.without_url(), "could not send notification")
            }
        }
    }
}

fn discord_body(icon: &str, message: &str) -> Value {
    json!({
        "content": format!("{icon} **{TITLE}**\n\n{message}"),
        // A repository name or log line must not ping anyone.
        "allowed_mentions": { "parse": [] },
    })
}

/// Slack reads `&`, `<` and `>` as markup.
fn slack_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[async_trait]
impl Notifier for Webhook {
    async fn success(&self, message: &str) {
        self.send(true, message).await;
    }

    async fn failure(&self, message: &str) {
        self.send(false, message).await;
    }
}

/// Sends each message to every channel.
pub struct Fanout(pub Vec<Arc<dyn Notifier>>);

#[async_trait]
impl Notifier for Fanout {
    async fn success(&self, message: &str) {
        for notifier in &self.0 {
            notifier.success(message).await;
        }
    }

    async fn failure(&self, message: &str) {
        for notifier in &self.0 {
            notifier.failure(message).await;
        }
    }
}
