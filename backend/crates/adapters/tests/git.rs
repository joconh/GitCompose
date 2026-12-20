//! Against a real bare repository on disk.
use std::fs;
use std::path::Path;

use git_compose_adapters::git::{GitConfig, LibGit};
use git_compose_application::ports::{ChangeKind, GitRepository};
use git2::{Repository, Signature};
use tempfile::TempDir;

fn commit(repo: &Repository, file: &str, content: &str, message: &str) {
    let path = repo.workdir().unwrap().join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new(file)).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let who = Signature::now("t", "t@example.com").unwrap();
    let parent = repo.head().ok().map(|h| h.peel_to_commit().unwrap());
    let parents: Vec<_> = parent.iter().collect();
    repo.commit(Some("HEAD"), &who, &who, message, &tree, &parents)
        .unwrap();
}

fn push(repo: &Repository) {
    let branch = repo.head().unwrap().name().unwrap().to_string();
    repo.find_remote("origin")
        .unwrap()
        .push(&[format!("{branch}:{branch}")], None)
        .unwrap();
}

struct Fixture {
    root: TempDir,
    author: Repository,
    agent: LibGit,
}

/// A bare remote, an author clone with one commit, and an agent not yet cloned.
fn fixture() -> Fixture {
    let root = tempfile::tempdir().unwrap();
    let remote = root.path().join("remote.git");
    Repository::init_bare(&remote).unwrap();
    let url = remote.to_str().unwrap().to_string();
    let author = Repository::init(root.path().join("author")).unwrap();
    author.remote("origin", &url).unwrap();
    commit(&author, "web/docker-compose.yml", "v1", "first");
    push(&author);
    let head = author.head().unwrap().name().unwrap().to_string();
    Repository::open_bare(&remote)
        .unwrap()
        .set_head(&head)
        .unwrap();
    let agent = LibGit::new(GitConfig {
        url: Some(url),
        work_dir: root.path().join("work"),
        ssh_key: None,
        known_hosts: None,
        ..GitConfig::default()
    });
    Fixture {
        root,
        author,
        agent,
    }
}

#[tokio::test]
async fn clones_once() {
    let f = fixture();
    assert!(f.agent.ensure_cloned().await.unwrap());
    assert!(!f.agent.ensure_cloned().await.unwrap());
    assert_eq!(f.agent.head().await.unwrap().message, "first");
}

#[tokio::test]
async fn fast_forwards_and_reports_changed_files() {
    let f = fixture();
    f.agent.ensure_cloned().await.unwrap();
    assert!(f.agent.update().await.unwrap().changed_files.is_empty());

    commit(&f.author, "web/docker-compose.yml", "v2", "second\n\nbody");
    commit(&f.author, "db/new.conf", "x", "third");
    push(&f.author);

    let mut changed = f.agent.update().await.unwrap().changed_files;
    changed.sort();
    assert_eq!(changed, ["db/new.conf", "web/docker-compose.yml"]);
    assert_eq!(f.agent.head().await.unwrap().message, "third");
    let content = fs::read_to_string(f.root.path().join("work/web/docker-compose.yml")).unwrap();
    assert_eq!(content, "v2");
}

#[tokio::test]
async fn refuses_to_merge_a_diverged_clone() {
    let f = fixture();
    f.agent.ensure_cloned().await.unwrap();
    let local = Repository::open(f.root.path().join("work")).unwrap();
    commit(&local, "local.txt", "x", "local only");
    commit(&f.author, "remote.txt", "y", "remote only");
    push(&f.author);

    let error = f.agent.update().await.unwrap_err();
    assert!(error.to_string().contains("diverged"), "{error}");
    assert!(!f.root.path().join("work/remote.txt").exists());
}

#[tokio::test]
async fn follows_a_force_push_when_asked() {
    let f = fixture();
    f.agent.ensure_cloned().await.unwrap();
    commit(&f.author, "web/docker-compose.yml", "v2", "second");
    push(&f.author);
    f.agent.update().await.unwrap();

    // The author rewrites history: the second commit is replaced by another.
    let branch = f.author.head().unwrap().name().unwrap().to_string();
    let first = f
        .author
        .head()
        .unwrap()
        .peel_to_commit()
        .unwrap()
        .parent(0)
        .unwrap();
    f.author
        .reset(first.as_object(), git2::ResetType::Hard, None)
        .unwrap();
    commit(
        &f.author,
        "web/docker-compose.yml",
        "v2-rewritten",
        "second, again",
    );
    f.author
        .find_remote("origin")
        .unwrap()
        .push(&[format!("+{branch}:{branch}")], None)
        .unwrap();

    // By default it is reported and nothing moves.
    let error = f.agent.update().await.unwrap_err();
    assert!(
        error.to_string().contains("GIT_FOLLOW_FORCE_PUSHES"),
        "{error}"
    );
    let work = f.root.path().join("work");
    assert_eq!(
        fs::read_to_string(work.join("web/docker-compose.yml")).unwrap(),
        "v2"
    );

    // Asked to follow, it resets and reports what changed.
    let follower = LibGit::new(GitConfig {
        url: Some(url_of(&f)),
        work_dir: work.clone(),
        follow_force_pushes: true,
        ..GitConfig::default()
    });
    let update = follower.update().await.unwrap();
    assert_eq!(update.changed_files, ["web/docker-compose.yml"]);
    assert_eq!(
        fs::read_to_string(work.join("web/docker-compose.yml")).unwrap(),
        "v2-rewritten"
    );
    assert!(follower.update().await.unwrap().changed_files.is_empty());
}

#[tokio::test]
async fn cloning_without_a_url_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let agent = LibGit::new(GitConfig {
        url: None,
        work_dir: dir.path().to_path_buf(),
        ssh_key: None,
        known_hosts: None,
        ..GitConfig::default()
    });
    assert!(agent.ensure_cloned().await.is_err());
}

#[tokio::test]
async fn recovers_once_an_empty_repository_gets_its_first_commit() {
    let root = tempfile::tempdir().unwrap();
    let remote = root.path().join("remote.git");
    Repository::init_bare(&remote).unwrap();
    let url = remote.to_str().unwrap().to_string();
    let agent = LibGit::new(GitConfig {
        url: Some(url.clone()),
        work_dir: root.path().join("work"),
        ssh_key: None,
        known_hosts: None,
        ..GitConfig::default()
    });
    let error = agent.ensure_cloned().await.unwrap_err();
    assert!(error.to_string().contains("no commits"), "{error}");

    let author = Repository::init(root.path().join("author")).unwrap();
    author.remote("origin", &url).unwrap();
    commit(&author, "README.md", "x", "first");
    push(&author);
    let head = author.head().unwrap().name().unwrap().to_string();
    Repository::open_bare(&remote)
        .unwrap()
        .set_head(&head)
        .unwrap();

    assert!(agent.ensure_cloned().await.unwrap());
    assert_eq!(agent.head().await.unwrap().message, "first");
}

#[tokio::test]
async fn lists_the_files_that_differ_between_two_commits() {
    let f = fixture();
    f.agent.ensure_cloned().await.unwrap();
    let first = f.agent.head().await.unwrap().hash;
    commit(&f.author, "web/nginx.conf", "x", "second");
    commit(&f.author, "other/a", "y", "third");
    push(&f.author);
    f.agent.update().await.unwrap();
    let second = f.agent.head().await.unwrap().hash;

    let mut changed = f.agent.changed_between(&first, &second).await.unwrap();
    changed.sort();
    assert_eq!(changed, ["other/a", "web/nginx.conf"]);
    assert!(
        f.agent
            .changed_between(&second, &second)
            .await
            .unwrap()
            .is_empty()
    );
    // A commit that is not in the repository is an error, not an empty list.
    assert!(
        f.agent
            .changed_between(&"0".repeat(40), &second)
            .await
            .is_err()
    );
}

fn agent_in(root: &Path, url: &str, work: &Path) -> LibGit {
    let _ = root;
    LibGit::new(GitConfig {
        url: Some(url.to_string()),
        work_dir: work.to_path_buf(),
        ssh_key: None,
        known_hosts: None,
        ..GitConfig::default()
    })
}

fn url_of(f: &Fixture) -> String {
    f.root
        .path()
        .join("remote.git")
        .to_str()
        .unwrap()
        .to_string()
}

#[tokio::test]
async fn clones_into_a_directory_that_already_holds_the_agents_own_files() {
    // By default the database is in the work directory and is created first.
    let f = fixture();
    let work = f.root.path().join("occupied");
    fs::create_dir_all(work.join(".git-compose")).unwrap();
    fs::write(work.join(".git-compose/state.db"), "data").unwrap();
    let agent = agent_in(f.root.path(), &url_of(&f), &work);

    assert!(agent.ensure_cloned().await.unwrap());
    assert!(!agent.ensure_cloned().await.unwrap());
    assert_eq!(agent.head().await.unwrap().message, "first");
    assert!(work.join("web/docker-compose.yml").exists());
    assert_eq!(
        fs::read_to_string(work.join(".git-compose/state.db")).unwrap(),
        "data"
    );
    assert!(!work.join(".clone-in-progress").exists());
    // The clone is a working one: it can be updated.
    commit(&f.author, "web/nginx.conf", "x", "second");
    push(&f.author);
    let update = agent.update().await.unwrap();
    assert_eq!(update.changed_files, ["web/nginx.conf"]);
}

#[tokio::test]
async fn refuses_to_overwrite_a_file_that_is_in_the_way_and_moves_nothing() {
    let f = fixture();
    let work = f.root.path().join("occupied");
    fs::create_dir_all(&work).unwrap();
    fs::create_dir_all(work.join("web")).unwrap();
    fs::write(work.join("web/mine.txt"), "keep").unwrap();
    let agent = agent_in(f.root.path(), &url_of(&f), &work);

    let error = agent.ensure_cloned().await.unwrap_err();
    assert!(error.to_string().contains("web"), "{error}");
    assert!(!work.join(".git").exists());
    assert!(!work.join(".clone-in-progress").exists());
    assert_eq!(
        fs::read_to_string(work.join("web/mine.txt")).unwrap(),
        "keep"
    );
    assert!(!work.join("web/docker-compose.yml").exists());
}

#[tokio::test]
async fn an_empty_repository_beside_existing_files_is_not_kept_half_cloned() {
    let root = tempfile::tempdir().unwrap();
    let remote = root.path().join("remote.git");
    Repository::init_bare(&remote).unwrap();
    let work = root.path().join("work");
    fs::create_dir_all(work.join(".git-compose")).unwrap();
    let agent = agent_in(root.path(), remote.to_str().unwrap(), &work);

    let error = agent.ensure_cloned().await.unwrap_err();
    assert!(error.to_string().contains("no commits"), "{error}");
    assert!(!work.join(".git").exists());
    assert!(!work.join(".clone-in-progress").exists());
    assert!(work.join(".git-compose").exists());
}

#[tokio::test]
async fn exports_a_directory_as_it_was_at_a_commit() {
    let f = fixture();
    f.agent.ensure_cloned().await.unwrap();
    commit(&f.author, "web/nginx/site.conf", "old-conf", "second");
    commit(&f.author, "other/docker-compose.yml", "other", "third");
    let old = f
        .author
        .head()
        .unwrap()
        .peel_to_commit()
        .unwrap()
        .id()
        .to_string();
    commit(&f.author, "web/docker-compose.yml", "v2", "fourth");
    commit(&f.author, "web/nginx/site.conf", "new-conf", "fifth");
    push(&f.author);
    f.agent.update().await.unwrap();

    let dest = f.root.path().join("snap/web");
    fs::create_dir_all(&dest).unwrap();
    fs::write(dest.join("stale.txt"), "left over").unwrap();
    f.agent
        .export(&old, "web", dest.to_str().unwrap())
        .await
        .unwrap();
    assert_eq!(
        fs::read_to_string(dest.join("docker-compose.yml")).unwrap(),
        "v1"
    );
    assert_eq!(
        fs::read_to_string(dest.join("nginx/site.conf")).unwrap(),
        "old-conf"
    );
    assert!(
        !dest.join("stale.txt").exists(),
        "the old contents are replaced"
    );
    assert!(!dest.join("other").exists());
}

#[tokio::test]
async fn concurrent_exports_into_one_parent_do_not_mix() {
    let f = fixture();
    f.agent.ensure_cloned().await.unwrap();
    commit(&f.author, "other/docker-compose.yml", "other", "second");
    push(&f.author);
    f.agent.update().await.unwrap();
    let head = f.agent.head().await.unwrap().hash;
    let web = f.root.path().join("snap/web");
    let other = f.root.path().join("snap/other");
    let (a, b) = tokio::join!(
        f.agent.export(&head, "web", web.to_str().unwrap()),
        f.agent.export(&head, "other", other.to_str().unwrap()),
    );
    a.unwrap();
    b.unwrap();
    assert_eq!(
        fs::read_to_string(web.join("docker-compose.yml")).unwrap(),
        "v1"
    );
    assert_eq!(
        fs::read_to_string(other.join("docker-compose.yml")).unwrap(),
        "other"
    );
    assert!(!web.join("other").exists() && !other.join("web").exists());
}

#[tokio::test]
async fn exporting_an_unknown_commit_or_directory_is_an_error_and_leaves_dest_alone() {
    let f = fixture();
    f.agent.ensure_cloned().await.unwrap();
    let head = f.agent.head().await.unwrap().hash;
    let dest = f.root.path().join("snap/web");
    fs::create_dir_all(&dest).unwrap();
    fs::write(dest.join("keep.txt"), "kept").unwrap();
    let dest_str = dest.to_str().unwrap();
    assert!(
        f.agent
            .export("0123456789abcdef0123456789abcdef01234567", "web", dest_str)
            .await
            .is_err()
    );
    assert!(f.agent.export(&head, "missing", dest_str).await.is_err());
    assert_eq!(fs::read_to_string(dest.join("keep.txt")).unwrap(), "kept");
}

#[tokio::test]
async fn previews_what_an_update_would_bring_without_applying_it() {
    let f = fixture();
    assert!(
        f.agent
            .incoming()
            .await
            .unwrap_err()
            .to_string()
            .contains("not been cloned")
    );
    f.agent.ensure_cloned().await.unwrap();
    assert!(f.agent.incoming().await.unwrap().is_none());

    commit(&f.author, "web/docker-compose.yml", "v2", "bump web");
    commit(&f.author, "db/docker-compose.yml", "new", "add db");
    push(&f.author);
    let before = f.agent.head().await.unwrap();

    let incoming = f.agent.incoming().await.unwrap().unwrap();
    assert_eq!(incoming.commit.message, "add db");
    assert!(!incoming.rewritten);
    let mut changes = incoming.changes;
    changes.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        changes,
        [
            ("db/docker-compose.yml".to_string(), ChangeKind::Added),
            ("web/docker-compose.yml".to_string(), ChangeKind::Modified),
        ]
    );
    // Nothing moved: not the branch, not the files.
    assert_eq!(f.agent.head().await.unwrap(), before);
    let content = fs::read_to_string(f.root.path().join("work/web/docker-compose.yml")).unwrap();
    assert_eq!(content, "v1");
    assert!(!f.root.path().join("work/db").exists());
    // And the real update still finds the same files.
    assert_eq!(f.agent.update().await.unwrap().changed_files.len(), 2);
}

#[tokio::test]
async fn a_preview_of_a_diverged_clone_says_so() {
    let f = fixture();
    f.agent.ensure_cloned().await.unwrap();
    let local = Repository::open(f.root.path().join("work")).unwrap();
    commit(&local, "local.txt", "x", "local only");
    commit(&f.author, "remote.txt", "y", "remote only");
    push(&f.author);
    let error = f.agent.incoming().await.unwrap_err();
    assert!(error.to_string().contains("diverged"), "{error}");
}
