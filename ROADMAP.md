# Roadmap

git-compose aims to be Argo CD for Docker Compose: a small agent for a single
Docker host. Milestones are in order; each ships as a minor version.

## Where it stands

The agent polls Git (and a signed push webhook), runs `docker compose up -d`
for services whose files changed, retries failures, keeps a history, and shows
whether each service matches Git. Release 1.3.0 also lets you control it: a
manual or automatic sync policy per service, self-heal, prune, rollback with a
pause, deploy order and hooks, and flags for a changed secret or a newer image.

Milestones 1.3 and 1.4 shipped together in 1.3.0. Release 1.5.0 adds users, roles and OIDC. Release 1.4.0 added the hardening and
reliability work listed under "1.3.2 and 1.4".

## 1.1: CI and releases

- [x] Publish only after the tests pass
- [x] Run browser tests and the Docker tests (`docker_live`, `migration_live`,
      `secrets_live`) in CI; `bitwarden_live` stays manual
- [x] Build the image on pull requests
- [x] One version number, from `backend/Cargo.toml`; tags publish numbered
      releases (see the README)
- [x] Docker Compose pinned by checksum
- [x] Dependabot, and a weekly vulnerability audit
- [x] `GET /api/v1/health`, a Docker `HEALTHCHECK`, and the version in the dashboard
- [x] Update Docker Compose to 5.8.1 (CI runs the Docker tests; check on a real host before releasing)
- [x] Fix the vulnerabilities `npm audit` reports (`overrides` in `frontend/package.json`; drop them once upstream releases catch up)

## 1.2: reliable deploys

Needed before the sync status can be trusted.

- [x] Persistent state outside the Git clone (SQLite is the proposal)
- [x] Record every deploy: commit, trigger, times, result, output with secrets removed
- [x] Retry failed deploys with backoff, also after the agent restarts
- [x] Recreate containers when mounted files change
- [x] Escape notification text (Telegram Markdown may reject names with `_`)
- [x] Report duplicate service names
- [x] Recover interrupted migrations; check free disk space first

## 1.3: see the state (released in 1.3.0)

- [x] Sync status per service: `Synced`, `OutOfSync`, `Failed`, `Progressing`
- [x] Drift detection, comparing `docker compose config --hash` with the containers'
  `com.docker.compose.config-hash` label (a short spike comes first)
- [x] Diff of what runs against what Git wants, secrets masked (the compose file
  against the last deployed one, placeholders unresolved; comparing with the
  running containers is not done)
- [x] History tab
- [x] Signed (HMAC) push webhook; polling stays as the fallback (GitHub and
  Gitea, and GitLab's secret token since 1.3.2)

## 1.4: control (released in 1.3.0)

- [x] Sync policy per service: automatic or manual (`gitcompose.sync` label)
- [x] Self-heal: redeploy when drift is found (opt in, `gitcompose.self_heal`)
- [x] Prune: `docker compose down` for deleted directories (opt in, never volumes)
- [x] Rollback to an earlier commit, pausing automatic sync
- [x] Deploy order and hooks (`gitcompose.after`, `gitcompose.pre_deploy`, `gitcompose.post_deploy`)
- [x] Flag newer image digests and changed vault secrets

## Custom actions

- [x] `actions.yml` per service: buttons that run a command, with confirmation,
  run history and output ([guide](./docs/guides/custom-actions.md))

## 1.3.2 and 1.4 (released in 1.4.0)

- [x] Fixes from a code review: self-heal and stopped containers, rollback export
  collisions, merge keys, the environment Compose sees, paused services
- [x] Sessions expire on the server after 30 days, at most 50 are kept, failed
  logins are handled one at a time, and `ADMIN_TOKEN` needs 16 characters
- [x] Multi-arch image (amd64 and arm64) from the next release
- [x] Actions pinned by commit, SBOM, provenance and keyless signing of releases, a vulnerability scan of the image on pull requests, `latest` moved only after the tag and release exist
- [x] The poll loop is restarted if it panics
- [x] `GIT_TOKEN` for `https://` repositories
- [x] `GIT_FOLLOW_FORCE_PUSHES` to recover from a force push
- [x] Dashboard: polling skips a busy or hidden tab, a banner when the agent stops answering, log streams reconnect (and return to the login if the session ended), the maintenance dialog is labelled and closes with Escape
- [x] `git-compose-server backup <file>` copies `state.db` safely while the agent runs
- [x] Prometheus metrics at `/api/v1/metrics` (`METRICS_TOKEN`)
- [x] Timeouts on Compose (30 min for `up`, 10 for `down` and hooks, 2 for `config`), `bw` (2 min per call) and Git (10 min)
- [x] Rollback is refused, naming the files, when the service uses relative bind mounts or `env_file`s that Git does not have
- [x] Project names follow Compose (`my.app` is `myapp`), and a directory that fails to read stops sync and prune instead of looking like a deleted service
- [x] A one-shot container that exited cleanly is not drift, and the configuration hashes are read again after a deploy
- [x] A deploy a sync owes is written down before it runs, so a crash or a shutdown in between no longer loses it: it is retried at the next start
- [x] A migration stops every running container of the project, not only those labelled `gitcompose.depends_on`, so a worker cannot write between the dump and the swap
- [x] System prune waits for running deploys and migrations, and holds back new ones until it is done
- [x] Signing out, or a session expiring, closes the log and stats streams it opened (checked every second)
- [x] Dashboard: the maintenance dialog keeps Tab inside it and returns focus when it closes; the logs have a **Text view** (plain text, no colour codes, last 1000 lines) for screen readers, selection and search

## 1.5 (released in 1.5.0)

- [x] Users and roles: local accounts (Argon2id passwords), the roles viewer, operator and admin, enforced on every route, and an audit log ([guide](./docs/guides/users-and-oidc.md))
- [x] Sign-in through OIDC (authorization code with PKCE), with the role taken from the person's groups ([guide](./docs/guides/users-and-oidc.md#signing-in-through-oidc))
- [x] **Preview** in the dashboard (and `POST /api/v1/sync/preview`) lists what the next sync would deploy, hold back or remove, without applying it
- [x] Recipes for Renovate, Dependabot and Diun ([guide](./docs/guides/keeping-images-updated.md))
- [x] `NOTIFY_URL` sends notifications to Slack, Discord, ntfy, Gotify or any JSON receiver, next to Telegram ([guide](./docs/guides/notifications.md))
- [x] `*.sops.env` files (SOPS, age) in a service directory are decrypted at deploy time and passed to Compose as variables ([guide](./docs/guides/secrets-in-git.md))
- [x] The dashboard's Text view of the logs, a maintenance dialog that traps focus, and signing out closing the log streams

## Later

- Run as a non-root user (needs a convention for the Docker socket group and the
  `/root/.ssh` mount)
- Scheduled PostgreSQL backups with retention and restore
- Security: SSH host keys verified by default

## Not planned

Multiple hosts, per-service permissions, other secret stores. Ideas and pull
requests for these are welcome in the issues, but they are not on the plan.

## Open questions

- Should self-heal and prune ever be on by default? Proposed: no.
- How much history to keep? Proposed: the last 50 deploys per service.
