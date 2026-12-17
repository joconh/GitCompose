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
        let header = format!("{icon} **GitOps Agent**\n\n");
        let marked = format!("{header}{}", escape_markdown(message));
        let mut result = self.post(token, chat_id, &marked, Some("Markdown")).await;
        // Markdown is a nicety: if Telegram still cannot parse it, say it plainly.
        if matches!(&result, Ok(response) if response.status() == reqwest::StatusCode::BAD_REQUEST)
        {
            tracing::warn!("Telegram could not parse a message; resending as plain text");
            result = self
                .post(token, chat_id, &format!("{header}{message}"), None)
                .await;
        }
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

    async fn post(
        &self,
        token: &str,
        chat_id: &str,
        text: &str,
        parse_mode: Option<&str>,
    ) -> reqwest::Result<reqwest::Response> {
        let mut body = json!({ "chat_id": chat_id, "text": text });
        if let Some(mode) = parse_mode {
            body["parse_mode"] = json!(mode);
        }
        self.http
            .post(format!("{}/bot{token}/sendMessage", self.base_url))
            .timeout(Duration::from_secs(5))
            .json(&body)
            .send()
            .await
    }
}

/// Escapes what Telegram's Markdown would read as formatting (`_`, `*`, `[`),
/// leaving backtick code spans as written. An unpaired backtick would swallow
/// the rest of the message, so then every backtick is escaped instead.
pub fn escape_markdown(text: &str) -> String {
    let paired = text.matches('`').count().is_multiple_of(2);
    let mut out = String::with_capacity(text.len());
    let mut in_code = false;
    for c in text.chars() {
        match c {
            '`' if paired => {
                in_code = !in_code;
                out.push(c);
            }
            '`' | '_' | '*' | '[' if !in_code => {
                out.push('\\');
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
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
