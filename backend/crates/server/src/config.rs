//! Environment variables, read once at startup.

use std::path::PathBuf;
use std::time::Duration;

use git_compose_adapters::bitwarden::BitwardenConfig;
use git_compose_adapters::http::{MIN_METRICS_TOKEN, MIN_SECRET};
use git_compose_adapters::notify::Format;

pub struct Config {
    pub repo_url: Option<String>,
    pub work_dir: PathBuf,
    /// Holds the database. Outside the Git tree's tracked files, and ignored by the catalog.
    pub state_dir: PathBuf,
    pub poll_interval: Duration,
    pub ssh_key: Option<String>,
    pub known_hosts: Option<String>,
    /// Access token for an `https://` repository.
    pub git_token: Option<String>,
    pub git_user: Option<String>,
    /// Reset the clone when the upstream history is rewritten.
    pub git_follow_force_pushes: bool,
    pub bitwarden: BitwardenConfig,
    pub telegram_token: Option<String>,
    pub telegram_chat: Option<String>,
    /// Where to also send notifications, and in what shape.
    pub notify_url: Option<String>,
    pub notify_format: Format,
    pub admin_token: String,
    /// Turns on the push webhook; it is off without one.
    pub webhook_secret: Option<String>,
    /// Turns on `/api/v1/metrics`; it is off without one.
    pub metrics_token: Option<String>,
    pub secure_cookie: bool,
    pub port: u16,
    pub static_dir: PathBuf,
}

impl Config {
    /// `variable` looks a name up; blank values count as unset.
    pub fn from_vars(variable: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let get = |name: &str| variable(name).filter(|v| !v.trim().is_empty());
        let flag = |name: &str| get(name).is_some_and(|v| v.eq_ignore_ascii_case("true"));
        let number = |name: &str, default: u64| match get(name) {
            None => Ok(default),
            Some(value) => value
                .parse::<u64>()
                .ok()
                .filter(|n| *n > 0)
                .ok_or_else(|| format!("{name} must be a positive number")),
        };
        let webhook_secret = get("WEBHOOK_SECRET");
        if let Some(secret) = &webhook_secret
            && secret.len() < MIN_SECRET
        {
            return Err(format!(
                "WEBHOOK_SECRET must have at least {MIN_SECRET} characters. Try: openssl rand -hex 32"
            ));
        }
        let metrics_token = get("METRICS_TOKEN");
        if let Some(token) = &metrics_token
            && token.len() < MIN_METRICS_TOKEN
        {
            return Err(format!(
                "METRICS_TOKEN must have at least {MIN_METRICS_TOKEN} characters. Try: openssl rand -hex 32"
            ));
        }
        let notify_url = get("NOTIFY_URL");
        if notify_url
            .as_deref()
            .is_some_and(|u| !u.starts_with("http://") && !u.starts_with("https://"))
        {
            return Err("NOTIFY_URL must start with http:// or https://".into());
        }
        let notify_format = get("NOTIFY_FORMAT").map_or(Ok(Format::Json), |f| f.parse())?;
        let work_dir = get("WORK_DIR").map_or_else(|| "/data".into(), PathBuf::from);
        Ok(Self {
            repo_url: get("GIT_REPO_URL"),
            // Hidden directories are skipped when services are looked for.
            state_dir: get("STATE_DIR")
                .map_or_else(|| work_dir.join(".git-compose"), PathBuf::from),
            work_dir,
            poll_interval: Duration::from_secs(number("POLL_INTERVAL", 300)?),
            ssh_key: get("SSH_PRIVATE_KEY"),
            known_hosts: get("SSH_KNOWN_HOSTS"),
            git_token: get("GIT_TOKEN"),
            git_user: get("GIT_USERNAME"),
            git_follow_force_pushes: flag("GIT_FOLLOW_FORCE_PUSHES"),
            bitwarden: BitwardenConfig {
                server: get("BW_HOST"),
                client_id: get("BW_CLIENTID"),
                client_secret: get("BW_CLIENTSECRET"),
                password: get("BW_PASSWORD"),
                session: get("BW_SESSION"),
                insecure_tls: flag("BW_INSECURE_TLS"),
                ca_file: get("BW_CA_FILE"),
                ..BitwardenConfig::default()
            },
            telegram_token: get("TELEGRAM_BOT_TOKEN"),
            telegram_chat: get("TELEGRAM_CHAT_ID"),
            notify_url,
            notify_format,
            admin_token: admin_token(get("ADMIN_TOKEN"))?,
            webhook_secret,
            metrics_token,
            secure_cookie: flag("COOKIE_SECURE"),
            port: u16::try_from(number("PORT", 8000)?).map_err(|_| "PORT must be below 65536")?,
            static_dir: get("STATIC_DIR").map_or_else(|| "static".into(), PathBuf::from),
        })
    }
}

/// Shortest token accepted, so a guessable one is refused at startup.
const MIN_ADMIN_TOKEN: usize = 16;

fn admin_token(value: Option<String>) -> Result<String, String> {
    let token = value.ok_or("ADMIN_TOKEN is required: it protects the dashboard and API")?;
    if token.len() < MIN_ADMIN_TOKEN {
        return Err(format!(
            "ADMIN_TOKEN must be at least {MIN_ADMIN_TOKEN} characters; try `openssl rand -hex 32`"
        ));
    }
    Ok(token)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "0123456789abcdef";

    fn read(pairs: &[(&str, &str)]) -> Result<Config, String> {
        Config::from_vars(|name| {
            pairs
                .iter()
                .find(|(k, _)| *k == name)
                .map(|(_, v)| v.to_string())
        })
    }

    #[test]
    fn needs_an_admin_token() {
        assert!(read(&[]).err().unwrap().contains("ADMIN_TOKEN"));
        assert!(read(&[("ADMIN_TOKEN", "  ")]).is_err());
    }

    #[test]
    fn reads_an_https_token_for_git() {
        let config = read(&[
            ("ADMIN_TOKEN", TOKEN),
            ("GIT_TOKEN", "ghp_x"),
            ("GIT_USERNAME", "oauth2"),
        ])
        .unwrap();
        assert_eq!(config.git_token.as_deref(), Some("ghp_x"));
        assert_eq!(config.git_user.as_deref(), Some("oauth2"));
        assert_eq!(read(&[("ADMIN_TOKEN", TOKEN)]).unwrap().git_token, None);
    }

    #[test]
    fn metrics_are_off_without_a_token_and_need_a_long_one() {
        assert_eq!(read(&[("ADMIN_TOKEN", TOKEN)]).unwrap().metrics_token, None);
        let on = read(&[("ADMIN_TOKEN", TOKEN), ("METRICS_TOKEN", TOKEN)]).unwrap();
        assert_eq!(on.metrics_token.as_deref(), Some(TOKEN));
        assert!(read(&[("ADMIN_TOKEN", TOKEN), ("METRICS_TOKEN", "short")]).is_err());
    }

    #[test]
    fn refuses_a_short_admin_token() {
        let error = read(&[("ADMIN_TOKEN", "short")]).err().unwrap();
        assert!(error.contains("at least 16"), "{error}");
    }

    #[test]
    fn keeps_the_existing_defaults() {
        let config = read(&[("ADMIN_TOKEN", TOKEN)]).unwrap();
        assert_eq!(config.work_dir, PathBuf::from("/data"));
        assert_eq!(config.state_dir, PathBuf::from("/data/.git-compose"));
        assert_eq!(config.poll_interval, Duration::from_secs(300));
        assert_eq!(config.port, 8000);
        assert_eq!(config.bitwarden.server, None);
        assert!(!config.bitwarden.insecure_tls);
        assert!(!config.secure_cookie);
    }

    #[test]
    fn reads_the_existing_variables() {
        let config = read(&[
            ("ADMIN_TOKEN", TOKEN),
            ("GIT_REPO_URL", "git@host:repo.git"),
            ("WORK_DIR", "/w"),
            ("POLL_INTERVAL", "5"),
            ("SSH_PRIVATE_KEY", "key"),
            ("BW_HOST", "https://vault"),
            ("BW_CLIENTID", "id"),
            ("BW_CLIENTSECRET", "cs"),
            ("BW_PASSWORD", "pw"),
            ("BW_SESSION", ""),
            ("BW_INSECURE_TLS", "TRUE"),
            ("TELEGRAM_BOT_TOKEN", "bot"),
            ("TELEGRAM_CHAT_ID", "chat"),
        ])
        .unwrap();
        assert_eq!(config.repo_url.as_deref(), Some("git@host:repo.git"));
        assert_eq!(config.work_dir, PathBuf::from("/w"));
        assert_eq!(config.poll_interval, Duration::from_secs(5));
        assert_eq!(config.ssh_key.as_deref(), Some("key"));
        assert_eq!(config.bitwarden.server.as_deref(), Some("https://vault"));
        assert_eq!(config.bitwarden.client_id.as_deref(), Some("id"));
        assert_eq!(config.bitwarden.session, None);
        assert!(config.bitwarden.insecure_tls);
        assert_eq!(config.telegram_token.as_deref(), Some("bot"));
        assert_eq!(config.telegram_chat.as_deref(), Some("chat"));
    }

    #[test]
    fn the_notification_url_and_format_are_checked() {
        let config = read(&[("ADMIN_TOKEN", TOKEN)]).unwrap();
        assert_eq!(config.notify_url, None);
        assert_eq!(config.notify_format, Format::Json);
        let set = read(&[
            ("ADMIN_TOKEN", TOKEN),
            ("NOTIFY_URL", "https://ntfy.sh/topic"),
            ("NOTIFY_FORMAT", "ntfy"),
        ])
        .unwrap();
        assert_eq!(set.notify_format, Format::Ntfy);
        assert!(read(&[("ADMIN_TOKEN", TOKEN), ("NOTIFY_URL", "ntfy.sh/x")]).is_err());
        assert!(read(&[("ADMIN_TOKEN", TOKEN), ("NOTIFY_FORMAT", "teams")]).is_err());
    }

    #[test]
    fn the_state_directory_follows_the_work_directory_unless_set() {
        let moved = read(&[("ADMIN_TOKEN", TOKEN), ("WORK_DIR", "/w")]).unwrap();
        assert_eq!(moved.state_dir, PathBuf::from("/w/.git-compose"));
        let set = read(&[("ADMIN_TOKEN", TOKEN), ("STATE_DIR", "/s")]).unwrap();
        assert_eq!(set.state_dir, PathBuf::from("/s"));
    }

    #[test]
    fn the_webhook_is_off_without_a_secret_and_needs_a_long_one() {
        assert_eq!(
            read(&[("ADMIN_TOKEN", TOKEN)]).unwrap().webhook_secret,
            None
        );
        assert_eq!(
            read(&[("ADMIN_TOKEN", TOKEN), ("WEBHOOK_SECRET", " ")])
                .unwrap()
                .webhook_secret,
            None
        );
        let secret = "0123456789abcdef";
        let on = read(&[("ADMIN_TOKEN", TOKEN), ("WEBHOOK_SECRET", secret)]).unwrap();
        assert_eq!(on.webhook_secret.as_deref(), Some(secret));
        let weak = read(&[("ADMIN_TOKEN", TOKEN), ("WEBHOOK_SECRET", "short")]);
        assert!(weak.err().unwrap().contains("WEBHOOK_SECRET"));
    }

    #[test]
    fn rejects_unusable_numbers() {
        for (name, value) in [
            ("POLL_INTERVAL", "0"),
            ("POLL_INTERVAL", "x"),
            ("PORT", "70000"),
        ] {
            let error = read(&[("ADMIN_TOKEN", TOKEN), (name, value)])
                .err()
                .unwrap();
            assert!(error.contains(name), "{error}");
        }
    }
}
