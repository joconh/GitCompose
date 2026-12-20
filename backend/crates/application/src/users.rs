//! User accounts: who exists, how they prove it, and what they may do.

use std::sync::Arc;

use git_compose_domain::user::{MIN_PASSWORD, Role, Source, User, check_password, check_username};

use crate::error::{Error, Result};
use crate::ports::{AuditEntry, AuditLog, Clock, NewUser, PasswordHasher, UserStore};

const WRONG: &str = "Wrong username or password";

pub struct Users {
    store: Arc<dyn UserStore>,
    hasher: Arc<dyn PasswordHasher>,
    clock: Arc<dyn Clock>,
}

impl Users {
    pub fn new(
        store: Arc<dyn UserStore>,
        hasher: Arc<dyn PasswordHasher>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            store,
            hasher,
            clock,
        }
    }

    pub async fn list(&self) -> Result<Vec<User>> {
        self.store.list().await
    }

    pub async fn get(&self, id: i64) -> Result<Option<User>> {
        self.store.get(id).await
    }

    /// A local user whose password the administrator chose: it must be replaced
    /// at the first sign-in.
    pub async fn create(&self, username: &str, password: &str, role: Role) -> Result<User> {
        check_username(username).map_err(Error::Invalid)?;
        check_password(password).map_err(Error::Invalid)?;
        let hash = self.hasher.hash(password).await?;
        self.store
            .create(
                &NewUser {
                    username: username.to_string(),
                    role,
                    source: Source::Local,
                    password_hash: Some(hash),
                    oidc_subject: None,
                    email: None,
                    must_change: true,
                },
                self.clock.now(),
            )
            .await
    }

    /// The user for a right username and password. The answer is the same for
    /// an unknown name, a wrong password, a disabled user and an OIDC user, and
    /// an unknown name still costs a hash, so neither the message nor the time
    /// tells which it was.
    pub async fn authenticate(&self, username: &str, password: &str) -> Result<User> {
        let found = self.store.find(username).await?;
        let Some((user, Some(hash))) = found.filter(|(u, _)| !u.disabled) else {
            let _ = self.hasher.hash(password).await;
            return Err(Error::Invalid(WRONG.into()));
        };
        if !self.hasher.verify(password, &hash).await {
            return Err(Error::Invalid(WRONG.into()));
        }
        self.store.touch_login(user.id, self.clock.now()).await?;
        Ok(user)
    }

    /// Replaces a password after checking the current one.
    pub async fn change_password(&self, id: i64, current: &str, new: &str) -> Result<()> {
        let user = self.existing(id).await?;
        let Some((_, Some(hash))) = self.store.find(&user.username).await? else {
            return Err(Error::Invalid("This account has no password".into()));
        };
        if !self.hasher.verify(current, &hash).await {
            return Err(Error::Invalid("The current password is wrong".into()));
        }
        check_password(new).map_err(Error::Invalid)?;
        if new == current {
            return Err(Error::Invalid("Choose a different password".into()));
        }
        let hash = self.hasher.hash(new).await?;
        self.store.set_password(id, &hash, false).await
    }

    /// An administrator sets a new password; the user must replace it.
    pub async fn reset_password(&self, id: i64, password: &str) -> Result<()> {
        let user = self.existing(id).await?;
        if user.source != Source::Local {
            return Err(Error::Invalid(
                "This account signs in with OIDC and has no password".into(),
            ));
        }
        check_password(password).map_err(Error::Invalid)?;
        let hash = self.hasher.hash(password).await?;
        self.store.set_password(id, &hash, true).await
    }

    pub async fn set_role(&self, id: i64, role: Role) -> Result<User> {
        let user = self.existing(id).await?;
        if user.role == Role::Admin && role != Role::Admin {
            self.keep_an_admin(&user).await?;
        }
        self.store.set_role(id, role).await?;
        self.existing(id).await
    }

    pub async fn set_disabled(&self, id: i64, disabled: bool) -> Result<User> {
        let user = self.existing(id).await?;
        if disabled {
            self.keep_an_admin(&user).await?;
        }
        self.store.set_disabled(id, disabled).await?;
        self.existing(id).await
    }

    pub async fn delete(&self, id: i64) -> Result<()> {
        let user = self.existing(id).await?;
        self.keep_an_admin(&user).await?;
        self.store.delete(id).await
    }

    /// Signs in a person the identity provider vouched for, creating the user
    /// the first time. `role` is what their groups give; none means no access.
    /// The role follows the groups at every sign-in.
    pub async fn sign_in_with_oidc(
        &self,
        subject: &str,
        name_hint: &str,
        email: Option<&str>,
        role: Option<Role>,
    ) -> Result<User> {
        let Some(role) = role else {
            return Err(Error::Invalid(
                "None of your groups gives access to git-compose".into(),
            ));
        };
        if let Some(user) = self.store.find_subject(subject).await? {
            if user.disabled {
                return Err(Error::Invalid("This account is disabled".into()));
            }
            if user.role != role {
                // Never leave the instance without an administrator.
                if user.role == Role::Admin && role != Role::Admin {
                    self.keep_an_admin(&user).await?;
                }
                self.store.set_role(user.id, role).await?;
            }
            if user.email.as_deref() != email {
                self.store.set_email(user.id, email).await?;
            }
            self.store.touch_login(user.id, self.clock.now()).await?;
            return self.existing(user.id).await;
        }
        let base: String = name_hint
            .chars()
            .filter(|c| c.is_alphanumeric() || matches!(c, '.' | '_' | '-' | '@' | '+'))
            .take(56)
            .collect();
        let base = if base.is_empty() {
            "user".to_string()
        } else {
            base
        };
        for attempt in 1..=20 {
            let username = if attempt == 1 {
                base.clone()
            } else {
                format!("{base}-{attempt}")
            };
            let created = self
                .store
                .create(
                    &NewUser {
                        username,
                        role,
                        source: Source::Oidc,
                        password_hash: None,
                        oidc_subject: Some(subject.to_string()),
                        email: email.map(str::to_string),
                        must_change: false,
                    },
                    self.clock.now(),
                )
                .await;
            match created {
                Ok(user) => {
                    self.store.touch_login(user.id, self.clock.now()).await?;
                    return Ok(user);
                }
                // The name is taken: try the next one.
                Err(Error::Invalid(_)) => continue,
                Err(other) => return Err(other),
            }
        }
        Err(Error::Invalid("Could not choose a username".into()))
    }

    async fn existing(&self, id: i64) -> Result<User> {
        self.store
            .get(id)
            .await?
            .ok_or_else(|| Error::NotFound(format!("User {id}")))
    }

    /// Refuses a change that would leave no enabled administrator.
    async fn keep_an_admin(&self, user: &User) -> Result<()> {
        if user.role == Role::Admin && !user.disabled && self.store.enabled_admins().await? <= 1 {
            return Err(Error::Invalid(
                "This is the last administrator; make another one first".into(),
            ));
        }
        Ok(())
    }
}

pub struct Audit {
    log: Arc<dyn AuditLog>,
    clock: Arc<dyn Clock>,
}

impl Audit {
    pub fn new(log: Arc<dyn AuditLog>, clock: Arc<dyn Clock>) -> Self {
        Self { log, clock }
    }

    /// Best effort: an audit that cannot be written is logged, not fatal.
    pub async fn record(&self, actor: &str, action: &str, target: &str, ok: bool) {
        let entry = AuditEntry {
            at: self.clock.now(),
            actor: actor.to_string(),
            action: action.to_string(),
            target: target.to_string(),
            outcome: if ok { "ok" } else { "failed" }.to_string(),
        };
        if let Err(error) = self.log.record(&entry).await {
            tracing::warn!(%error, action, "could not write the audit log");
        }
    }

    pub async fn recent(&self, limit: usize) -> Result<Vec<AuditEntry>> {
        self.log.recent(limit).await
    }
}

/// Shortest password, for messages.
pub const MIN_PASSWORD_LENGTH: usize = MIN_PASSWORD;
