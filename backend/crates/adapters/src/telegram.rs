use std::time::Duration;

use async_trait::async_trait;
use git_compose_application::ports::Notifier;
use serde_json::json;

pub const TELEGRAM_API: &str = "https://api.telegram.org";

pub struct Telegram {
    /// Token and chat id; notifications are off without both.
    target: Option<(String, String)>,
    base_url: String,
    http: reqwest::Client,
}

impl Telegram {
    pub fn new(token: Option<String>, chat_id: Option<String>, base_url: String) -> Self {
        Self {
            target: token.zip(chat_id),
            base_url,
            http: reqwest::Client::new(),
        }
    }

    async fn send(&self, icon: &str, message: &str) {
        let Some((token, chat_id)) = &self.target else {
            return;
        };
        let result = self
            .http
            .post(format!("{}/bot{token}/sendMessage", self.base_url))
            .timeout(Duration::from_secs(5))
            .json(&json!({
                "chat_id": chat_id,
                "text": format!("{icon} **GitOps Agent**\n\n{message}"),
                "parse_mode": "Markdown",
            }))
            .send()
            .await;
        // The URL carries the token, so it is stripped before logging.
        match result {
            Ok(response) if !response.status().is_success() => {
                tracing::warn!(status = %response.status(), "Telegram rejected a message")
            }
            Ok(_) => {}
            Err(error) => {
                tracing::warn!(error = %error.without_url(), "could not send notification")
            }
        }
    }
}

#[async_trait]
impl Notifier for Telegram {
    async fn success(&self, message: &str) {
        self.send("✅", message).await;
    }

    async fn failure(&self, message: &str) {
        self.send("❌", message).await;
    }
}
