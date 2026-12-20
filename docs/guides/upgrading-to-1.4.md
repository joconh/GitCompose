# Upgrading to 1.4

From 1.3.x. Read this before pulling the new image.

## Breaking

- **`ADMIN_TOKEN` must have at least 16 characters.** The agent refuses to start
  with a shorter one. Use `openssl rand -hex 32`. Sessions now also expire on the
  server after 30 days (at most 50 are kept).
- **`METRICS_TOKEN`**, if you set it, needs 16 characters as well.

## Behaviour changes

- Compose now sees only a short list of the agent's environment variables
  (`PATH`, `HOME`, `DOCKER_*`, `COMPOSE_*`, proxies, `LC_*`...). `${PORT}` in a
  service file no longer picks up the agent's own `PORT`; put it in the
  service's `.env`.
- A rollback is refused, naming the files, when the service uses relative bind
  mounts or `env_file`s that Git does not have at that commit.
- A migration stops every running container of the database's project, not only
  those labelled `gitcompose.depends_on`.
- A container that exited with code 0 (a job) is not drift, so self-heal does
  not run it again.
- A system prune waits for running deploys.
- Compose (30 minutes for `up`, 10 for `down` and hooks, 2 for `config`), `bw` (2 minutes per call) and Git (10 minutes) have timeouts.

## New

- The image is built for amd64 and arm64, and signed
  ([how to verify](../../README.md#releases)).
- `GIT_TOKEN` and `GIT_USERNAME` for `https://` repositories, and
  `GIT_FOLLOW_FORCE_PUSHES` to recover from a force push.
- GitLab push webhooks (`X-Gitlab-Token`).
- Prometheus metrics at `/api/v1/metrics` ([guide](./monitoring.md)).
- `git-compose-server backup <file>` ([guide](./backup-state.md)).
- A deploy a sync owes survives a crash or a restart.
