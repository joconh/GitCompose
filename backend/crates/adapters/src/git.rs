//! `GitRepository` on libgit2.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use git_compose_application::error::{Error, Result};
use git_compose_application::ports::{ChangeKind, Commit, GitRepository, Incoming, Update};
use git2::build::{CheckoutBuilder, RepoBuilder};
use git2::{
    CertificateCheckStatus, Cred, CredentialType, FetchOptions, RemoteCallbacks, Repository,
};

use crate::{blocking, external};

#[derive(Clone, Default)]
pub struct GitConfig {
    pub url: Option<String>,
    pub work_dir: PathBuf,
    /// Private key contents. Without it `~/.ssh/id_rsa` or the agent is used.
    pub ssh_key: Option<String>,
    /// `known_hosts` lines. Without them SSH host keys are not verified.
    pub known_hosts: Option<String>,
    /// An access token for `https://` repositories. Without it the Git
    /// credential helpers of the container are asked.
    pub https_token: Option<String>,
    /// The user name sent with the token. Hosts differ in whether they look at
    /// it; GitHub, GitLab and Gitea accept any non-empty one.
    pub https_user: Option<String>,
    /// When the upstream was rewritten (a force push), reset the clone to it
    /// instead of reporting that it has diverged. The clone never holds
    /// commits of its own, so only edits to tracked files are lost.
    pub follow_force_pushes: bool,
}

/// Longest a clone or fetch may take.
const NETWORK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10 * 60);

pub struct LibGit {
    config: Arc<GitConfig>,
}

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

fn install_known_hosts(lines: &str) -> Result<()> {
    let dir = home()
        .ok_or_else(|| Error::External("HOME is not set".into()))?
        .join(".ssh");
    fs::create_dir_all(&dir).map_err(external)?;
    fs::write(dir.join("known_hosts"), format!("{}\n", lines.trim())).map_err(external)
}

fn credentials(
    config: &GitConfig,
    url: &str,
    user: Option<&str>,
    allowed: CredentialType,
) -> std::result::Result<Cred, git2::Error> {
    let user = user.unwrap_or("git");
    if allowed.contains(CredentialType::SSH_KEY) {
        if let Some(key) = &config.ssh_key {
            let key = format!("{}\n", key.trim());
            return Cred::ssh_key_from_memory(user, None, &key, None);
        }
        if let Some(path) = home().map(|h| h.join(".ssh/id_rsa")).filter(|p| p.exists()) {
            return Cred::ssh_key(user, None, &path, None);
        }
        return Cred::ssh_key_from_agent(user);
    }
    if allowed.contains(CredentialType::USER_PASS_PLAINTEXT) {
        if let Some(token) = &config.https_token {
            let name = config.https_user.as_deref().unwrap_or("x-access-token");
            return Cred::userpass_plaintext(name, token);
        }
        return Cred::credential_helper(&git2::Config::open_default()?, url, Some(user));
    }
    Cred::default()
}

fn fetch_options(config: &GitConfig) -> FetchOptions<'_> {
    let mut callbacks = RemoteCallbacks::new();
    // libgit2 asks again after a rejection; one attempt is enough.
    let mut attempted = false;
    callbacks.credentials(move |url, user, allowed| {
        if std::mem::replace(&mut attempted, true) {
            return Err(git2::Error::from_str("authentication failed"));
        }
        credentials(config, url, user, allowed)
    });
    callbacks.certificate_check(|certificate, host| {
        // TLS certificates are always left to libgit2.
        if certificate.as_hostkey().is_some() && config.known_hosts.is_none() {
            tracing::warn!(host, "SSH host key not verified; set SSH_KNOWN_HOSTS");
            return Ok(CertificateCheckStatus::CertificateOk);
        }
        Ok(CertificateCheckStatus::CertificatePassthrough)
    });
    let mut options = FetchOptions::new();
    options.remote_callbacks(callbacks);
    options
}

fn open(config: &GitConfig) -> Result<Repository> {
    Repository::open(&config.work_dir).map_err(external)
}

/// Where a clone is made when the work directory already holds something.
const CLONE_DIR: &str = ".clone-in-progress";

fn clone(config: &GitConfig) -> Result<bool> {
    if config.work_dir.join(".git").exists() {
        return Ok(false);
    }
    let url = config
        .url
        .as_deref()
        .ok_or_else(|| Error::Invalid("GIT_REPO_URL is not set".into()))?;
    if let Some(lines) = &config.known_hosts {
        install_known_hosts(lines)?;
    }
    // Always beside the work directory's own files, then moved in with `.git`
    // last: a clone killed halfway must not leave a `.git` that looks finished.
    clone_beside_existing_files(config, url)
}

/// libgit2 clones only into an empty directory, but the agent keeps its own
/// database inside the work directory by default, and creates it before the
/// first clone. So the repository is cloned into a staging directory and then
/// moved in.
fn clone_beside_existing_files(config: &GitConfig, url: &str) -> Result<bool> {
    let staging = config.work_dir.join(CLONE_DIR);
    // Left by a clone that was interrupted.
    let _ = fs::remove_dir_all(&staging);
    let outcome = clone_into(config, url, &staging);
    let _ = fs::remove_dir_all(&staging);
    outcome.map(|()| true)
}

fn clone_into(config: &GitConfig, url: &str, staging: &Path) -> Result<()> {
    let repo = RepoBuilder::new()
        .fetch_options(fetch_options(config))
        .clone(url, staging)
        .map_err(external)?;
    if repo.is_empty().map_err(external)? {
        return Err(Error::Invalid("The repository has no commits yet".into()));
    }
    drop(repo);

    let mut names = Vec::new();
    for entry in fs::read_dir(staging).map_err(external)? {
        names.push(entry.map_err(external)?.file_name());
    }
    // Checked first, so that nothing is moved if something would be overwritten.
    for name in &names {
        if config.work_dir.join(name).exists() {
            return Err(Error::Invalid(format!(
                "Cannot clone: {} already exists in the work directory and the repository has a file of that name",
                name.to_string_lossy()
            )));
        }
    }
    // `.git` last: until it is there, the clone does not count as done.
    names.sort_by_key(|name| name.as_os_str() == ".git");
    for name in &names {
        fs::rename(staging.join(name), config.work_dir.join(name)).map_err(external)?;
    }
    Ok(())
}

/// Fetches and returns the branch, its reference name and the commit its
/// upstream is at.
fn fetch_upstream<'a>(
    config: &GitConfig,
    repo: &'a Repository,
) -> Result<(git2::Reference<'a>, String, git2::AnnotatedCommit<'a>)> {
    if let Some(lines) = &config.known_hosts {
        install_known_hosts(lines)?;
    }
    let head = repo.head().map_err(external)?;
    let branch_ref = head
        .name()
        .map_err(|_| Error::Invalid("HEAD is not a branch".into()))?
        .to_string();
    let remote_name = repo.branch_upstream_remote(&branch_ref).map_err(external)?;
    let remote_name = remote_name
        .as_str()
        .map_err(|_| Error::Invalid("Remote name is not UTF-8".into()))?;
    repo.find_remote(remote_name)
        .map_err(external)?
        .fetch::<&str>(&[], Some(&mut fetch_options(config)), None)
        .map_err(external)?;

    let upstream_ref = repo.branch_upstream_name(&branch_ref).map_err(external)?;
    let upstream_ref = upstream_ref
        .as_str()
        .map_err(|_| Error::Invalid("Upstream name is not UTF-8".into()))?;
    let upstream = repo.find_reference(upstream_ref).map_err(external)?;
    let target = repo
        .reference_to_annotated_commit(&upstream)
        .map_err(external)?;
    Ok((head, branch_ref, target))
}

const DIVERGED: &str = "The local clone has diverged from its upstream (a force push?). \
                        Set GIT_FOLLOW_FORCE_PUSHES=true to reset to the upstream";

/// What the next update would bring, without applying it. Only the
/// remote-tracking reference moves.
fn incoming(config: &GitConfig) -> Result<Option<Incoming>> {
    if !config.work_dir.join(".git").exists() {
        return Err(Error::Invalid(
            "The repository has not been cloned yet; the first sync clones it and deploys nothing"
                .into(),
        ));
    }
    let repo = open(config)?;
    let (head, _, target) = fetch_upstream(config, &repo)?;
    let head_id = head.peel_to_commit().map_err(external)?.id();
    if head_id == target.id() {
        return Ok(None);
    }
    let (analysis, _) = repo.merge_analysis(&[&target]).map_err(external)?;
    let rewritten = !analysis.is_fast_forward();
    if rewritten && !config.follow_force_pushes {
        if analysis.is_up_to_date() {
            return Ok(None);
        }
        return Err(Error::Invalid(DIVERGED.into()));
    }
    let commit = repo.find_commit(target.id()).map_err(external)?;
    let diff = repo
        .diff_tree_to_tree(
            Some(&head.peel_to_tree().map_err(external)?),
            Some(&commit.tree().map_err(external)?),
            None,
        )
        .map_err(external)?;
    let changes = diff
        .deltas()
        .filter_map(|delta| {
            let kind = match delta.status() {
                git2::Delta::Added => ChangeKind::Added,
                git2::Delta::Deleted => ChangeKind::Deleted,
                _ => ChangeKind::Modified,
            };
            let path = delta
                .new_file()
                .path()
                .or_else(|| delta.old_file().path())?;
            Some((path.to_string_lossy().into_owned(), kind))
        })
        .collect();
    Ok(Some(Incoming {
        commit: Commit {
            hash: commit.id().to_string(),
            message: commit
                .summary()
                .unwrap_or_default()
                .unwrap_or_default()
                .to_string(),
        },
        changes,
        rewritten,
    }))
}

fn fast_forward(config: &GitConfig) -> Result<Update> {
    let repo = open(config)?;
    let (head, branch_ref, target) = fetch_upstream(config, &repo)?;
    let (analysis, _) = repo.merge_analysis(&[&target]).map_err(external)?;
    let head_id = head.peel_to_commit().map_err(external)?.id();
    if head_id == target.id() {
        return Ok(Update::default());
    }
    // Upstream is behind the clone (rewound) or on another line (rewritten).
    let rewritten = !analysis.is_fast_forward();
    if rewritten && !config.follow_force_pushes {
        if analysis.is_up_to_date() {
            return Ok(Update::default());
        }
        return Err(Error::Invalid(DIVERGED.into()));
    }

    let old_tree = head.peel_to_tree().map_err(external)?;
    let new_commit = repo.find_commit(target.id()).map_err(external)?;
    let new_tree = new_commit.tree().map_err(external)?;
    let diff = repo
        .diff_tree_to_tree(Some(&old_tree), Some(&new_tree), None)
        .map_err(external)?;
    let changed_files = paths_of(&diff);

    if rewritten {
        tracing::warn!(
            from = %head_id,
            to = %target.id(),
            "the upstream was rewritten; resetting the clone to it"
        );
        repo.reset(new_commit.as_object(), git2::ResetType::Hard, None)
            .map_err(external)?;
        return Ok(Update { changed_files });
    }

    // Files first: if local edits conflict, the branch must not move.
    repo.checkout_tree(new_commit.as_object(), Some(CheckoutBuilder::new().safe()))
        .map_err(external)?;
    repo.find_reference(&branch_ref)
        .map_err(external)?
        .set_target(target.id(), "fast-forward")
        .map_err(external)?;
    Ok(Update { changed_files })
}

fn changed_files(config: &GitConfig, from: &str, to: &str) -> Result<Vec<String>> {
    let repo = open(config)?;
    let tree = |hash: &str| {
        repo.revparse_single(hash)
            .and_then(|object| object.peel_to_tree())
            .map_err(external)
    };
    let diff = repo
        .diff_tree_to_tree(Some(&tree(from)?), Some(&tree(to)?), None)
        .map_err(external)?;
    Ok(paths_of(&diff))
}

fn paths_of(diff: &git2::Diff) -> Vec<String> {
    let mut paths = Vec::new();
    for delta in diff.deltas() {
        for path in [delta.old_file().path(), delta.new_file().path()]
            .into_iter()
            .flatten()
        {
            let path = path.to_string_lossy().into_owned();
            if !paths.contains(&path) {
                paths.push(path);
            }
        }
    }
    paths
}

/// Writes `directory` of `commit` into `dest`. Only files are written: links
/// and submodules are left out. It is built beside `dest` and swapped in, so a
/// failure leaves `dest` as it was.
fn export_directory(config: &GitConfig, commit: &str, directory: &str, dest: &Path) -> Result<()> {
    let repo = open(config)?;
    let root = repo
        .revparse_single(commit)
        .and_then(|object| object.peel_to_tree())
        .map_err(external)?;
    let tree = if directory.is_empty() {
        root
    } else {
        let entry = root
            .get_path(Path::new(directory))
            .map_err(|_| Error::NotFound(format!("{directory} at {commit}")))?;
        entry
            .to_object(&repo)
            .and_then(|object| object.peel_to_tree())
            .map_err(external)?
    };
    let parent = dest
        .parent()
        .ok_or_else(|| Error::Invalid("The destination has no parent".into()))?;
    fs::create_dir_all(parent).map_err(external)?;
    // Unique per call: exports into one parent (one per service) may overlap.
    static EXPORTS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let building = parent.join(format!(
        ".building-{}-{}",
        std::process::id(),
        EXPORTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&building);
    let written = write_tree(&repo, &tree, &building);
    if let Err(error) = written {
        let _ = fs::remove_dir_all(&building);
        return Err(error);
    }
    let _ = fs::remove_dir_all(dest);
    fs::rename(&building, dest).map_err(external)
}

fn write_tree(repo: &Repository, tree: &git2::Tree, to: &Path) -> Result<()> {
    fs::create_dir_all(to).map_err(external)?;
    for entry in tree.iter() {
        let Some(name) = entry
            .name()
            .ok()
            .filter(|n| !n.contains(['/', '\\']) && *n != "..")
        else {
            continue;
        };
        match entry.kind() {
            Some(git2::ObjectType::Blob) if entry.filemode() != 0o120000 => {
                let blob = repo.find_blob(entry.id()).map_err(external)?;
                let path = to.join(name);
                fs::write(&path, blob.content()).map_err(external)?;
                #[cfg(unix)]
                if entry.filemode() == 0o100755 {
                    use std::os::unix::fs::PermissionsExt;
                    fs::set_permissions(&path, fs::Permissions::from_mode(0o755))
                        .map_err(external)?;
                }
            }
            Some(git2::ObjectType::Tree) => {
                let sub = repo.find_tree(entry.id()).map_err(external)?;
                write_tree(repo, &sub, &to.join(name))?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn head_commit(config: &GitConfig) -> Result<Commit> {
    let repo = open(config)?;
    let commit = repo
        .head()
        .and_then(|head| head.peel_to_commit())
        .map_err(external)?;
    Ok(Commit {
        hash: commit.id().to_string(),
        message: String::from_utf8_lossy(commit.message_bytes())
            .lines()
            .next()
            .unwrap_or_default()
            .to_string(),
    })
}

impl LibGit {
    pub fn new(config: GitConfig) -> Self {
        Self {
            config: Arc::new(config),
        }
    }

    async fn run<T: Send + 'static>(&self, work: fn(&GitConfig) -> Result<T>) -> Result<T> {
        let config = self.config.clone();
        // libgit2 has no timeout of its own. A call that hangs is given up on
        // (its thread ends whenever the network lets it) so that the poll
        // loop and the shutdown carry on.
        tokio::time::timeout(NETWORK_TIMEOUT, blocking(move || work(&config)))
            .await
            .map_err(|_| Error::External("the Git server did not answer in time".into()))?
    }
}

#[async_trait]
impl GitRepository for LibGit {
    async fn ensure_cloned(&self) -> Result<bool> {
        self.run(clone).await
    }

    async fn update(&self) -> Result<Update> {
        self.run(fast_forward).await
    }

    async fn head(&self) -> Result<Commit> {
        self.run(head_commit).await
    }

    async fn incoming(&self) -> Result<Option<Incoming>> {
        self.run(incoming).await
    }

    async fn changed_between(&self, from: &str, to: &str) -> Result<Vec<String>> {
        let config = self.config.clone();
        let (from, to) = (from.to_string(), to.to_string());
        blocking(move || changed_files(&config, &from, &to)).await
    }

    async fn export(&self, commit: &str, directory: &str, dest: &str) -> Result<()> {
        let config = self.config.clone();
        let (commit, directory, dest) =
            (commit.to_string(), directory.to_string(), dest.to_string());
        blocking(move || export_directory(&config, &commit, &directory, Path::new(&dest))).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_token(user: Option<&str>) -> GitConfig {
        GitConfig {
            https_token: Some("tok".into()),
            https_user: user.map(String::from),
            ..GitConfig::default()
        }
    }

    #[test]
    fn a_token_answers_a_password_prompt() {
        let url = "https://example.com/repo.git";
        let allowed = CredentialType::USER_PASS_PLAINTEXT;
        let cred = credentials(&with_token(None), url, None, allowed).unwrap();
        assert!(cred.has_username());
        assert_eq!(cred.credtype(), CredentialType::USER_PASS_PLAINTEXT.bits());
        credentials(&with_token(Some("oauth2")), url, Some("git"), allowed).unwrap();
    }
}
