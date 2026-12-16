//! Environment variables, read once at startup.

use std::path::PathBuf;
use std::time::Duration;

use git_compose_adapters::bitwarden::BitwardenConfig;

pub struct Config {
    pub repo_url: Option<String>,
    pub work_dir: PathBuf,
    /// Holds the database. Outside the Git tree's tracked files, and ignored by the catalog.
    pub state_dir: PathBuf,
    pub poll_interval: Duration,
    pub ssh_key: Option<String>,
    pub known_hosts: Option<String>,
    pub bitwarden: BitwardenConfig,
    pub telegram_token: Option<String>,
    pub telegram_chat: Option<String>,
    pub admin_token: String,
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
            admin_token: get("ADMIN_TOKEN")
                .ok_or("ADMIN_TOKEN is required: it protects the dashboard and API")?,
            secure_cookie: flag("COOKIE_SECURE"),
            port: u16::try_from(number("PORT", 8000)?).map_err(|_| "PORT must be below 65536")?,
            static_dir: get("STATIC_DIR").map_or_else(|| "static".into(), PathBuf::from),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn keeps_the_existing_defaults() {
        let config = read(&[("ADMIN_TOKEN", "t")]).unwrap();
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
            ("ADMIN_TOKEN", "t"),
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
    fn the_state_directory_follows_the_work_directory_unless_set() {
        let moved = read(&[("ADMIN_TOKEN", "t"), ("WORK_DIR", "/w")]).unwrap();
        assert_eq!(moved.state_dir, PathBuf::from("/w/.git-compose"));
        let set = read(&[("ADMIN_TOKEN", "t"), ("STATE_DIR", "/s")]).unwrap();
        assert_eq!(set.state_dir, PathBuf::from("/s"));
    }

    #[test]
    fn rejects_unusable_numbers() {
        for (name, value) in [
            ("POLL_INTERVAL", "0"),
            ("POLL_INTERVAL", "x"),
            ("PORT", "70000"),
        ] {
            let error = read(&[("ADMIN_TOKEN", "t"), (name, value)]).err().unwrap();
            assert!(error.contains(name), "{error}");
        }
    }
}
