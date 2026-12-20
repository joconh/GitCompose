//! Password hashing with Argon2id.

use argon2::Argon2;
use argon2::password_hash::{PasswordHasher as _, PasswordVerifier as _};
use async_trait::async_trait;
use git_compose_application::error::Result;
use git_compose_application::ports::PasswordHasher;

use crate::{blocking, external};

/// Argon2id with the library's defaults (19 MiB, 2 passes), salted at random.
/// The work runs off the async executor.
pub struct Argon2Hasher;

#[async_trait]
impl PasswordHasher for Argon2Hasher {
    async fn hash(&self, password: &str) -> Result<String> {
        let password = password.to_string();
        blocking(move || {
            Argon2::default()
                .hash_password(password.as_bytes())
                .map(|hash| hash.to_string())
                .map_err(external)
        })
        .await
    }

    async fn verify(&self, password: &str, hash: &str) -> bool {
        let (password, hash) = (password.to_string(), hash.to_string());
        blocking(move || {
            Ok(Argon2::default()
                .verify_password(password.as_bytes(), hash.as_str())
                .is_ok())
        })
        .await
        .unwrap_or(false)
    }
}
