# Upgrading to 1.0 (Rust backend)

Your service repository does not change: `<bw:ITEM:FIELD>` placeholders,
`gitops.*` labels and existing `_bkp_` backups keep working.

## Before you start

Note the image tag you run today (for example `0.0.2`). Running it again is the
rollback.

## Configuration

| Variable | Change |
|---|---|
| `ADMIN_TOKEN` | **New, required.** The agent does not start without it. Use a long random value, such as `openssl rand -hex 32`. |
| `BW_HOST` | **No default any more.** Set it to your vault URL. |
| `BW_INSECURE_TLS` | New. TLS is now verified; set `true` for a self-signed vault, or better, use `BW_CA_FILE`. |
| `BW_CA_FILE` | New. Path (inside the container) to your CA certificate. |
| `SSH_KNOWN_HOSTS` | New, optional. `known_hosts` lines; when set, the Git server's key is verified. |
| `COOKIE_SECURE` | New. Set `true` when the dashboard is served over HTTPS. |

`GIT_REPO_URL`, `WORK_DIR`, `POLL_INTERVAL`, `SSH_PRIVATE_KEY`, `BW_CLIENTID`,
`BW_CLIENTSECRET`, `BW_PASSWORD`, `BW_SESSION`, `TELEGRAM_BOT_TOKEN` and
`TELEGRAM_CHAT_ID` are unchanged.

Behind a reverse proxy, **check its settings before upgrading**: it must pass
WebSockets (the paths changed), forward `Host` and allow long requests. See
[Reverse proxy](./reverse-proxy.md).

## Give the agent time to stop

A database migration runs inside the agent. On `SIGTERM` the agent finishes the
deploys and migrations already running, refuses new ones, then exits. Docker
kills a container after 10 seconds by default, so raise that:

- `docker run --stop-timeout=3600 ...`
- in a compose file, `stop_grace_period: 1h`

The agent exits at once when nothing is being deployed. A timeout given on the
command line (`docker stop -t`, `docker restart -t`) overrides the setting above.

Skipped deploys are reported through Telegram. Redeploy them after the restart:
their commit is already pulled, so it will not trigger them again.

A crash, `docker kill` or a power cut during a migration still interrupts it.
Before deploying again, check for stopped dependent containers, a leftover
`<name>_green_migration` container, and the `_bkp_` and `_migration_temp`
directories next to the data directory.

## Bitwarden CLI

The image carries a recent Bitwarden CLI (the GPL `bw-oss` build, checked against
the checksum GitHub publishes) instead of 2023.10.0. To check it against your own
vault before relying on it, see [Checking the vault connection](./checking-the-vault.md).

## Behaviour changes

- **Secrets are passed literally.** Earlier releases pasted them into the compose
  file, where YAML and Compose's `$` expansion could alter them: a `#` cut a value
  short, line breaks became spaces, and `${NAME}` inside a secret was replaced by
  the agent's own environment variable. Now they reach the container exactly as
  stored. **If you stored `$$` in the vault to get a single `$`, change it to
  `$`.** The agent logs a warning naming the service when a secret contains `$`.

- A deploy with a secret that cannot be resolved now fails; it used to deploy
  the placeholder text.
- Prune keeps unused volumes unless you tick the box when confirming.
- Git updates are fast-forward only. A diverged clone is reported, not merged.
- An empty `WORK_DIR` is cloned on start. Nothing is deployed by that first clone.
- A service added by a commit is now deployed by the sync that pulls it.
- A database migration stops on SQL errors during restore, and on a
  `gitops.migration.driver` other than `postgres`.
- If Docker cannot be queried, a deploy is refused instead of skipping the
  migration check.
- Sessions are kept in memory: restarting the agent logs you out.

## API

The HTTP API moved to `/api/v1` and needs a session. Scripts that called the old
routes must log in first (`POST /api/v1/session` with `{"token": "..."}`) and
send the returned cookie. `git-compose-server openapi` prints the description.
The non-streaming `GET /containers/{id}/logs` endpoint was removed.
