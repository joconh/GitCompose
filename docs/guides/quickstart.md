# Quickstart

## You need

- Docker on the host.
- A Git repository where each service is a directory with a `docker-compose.yml`.
- An SSH key that can read that repository.
- A Bitwarden or Vaultwarden account with an API key, if you use secrets.

## 1. Settings

Create a `.env` file:

```bash
# Required: protects the dashboard and API. Try: openssl rand -hex 32
ADMIN_TOKEN=a_long_random_value

GIT_REPO_URL=git@github.com:you/your-services.git
# Seconds between checks
POLL_INTERVAL=300

# Bitwarden: vault URL, API key and master password
BW_HOST=https://vault.bitwarden.com
BW_CLIENTID=user.xxxxxxxx
BW_CLIENTSECRET=your_client_secret
BW_PASSWORD=your_master_password

# Optional notifications
TELEGRAM_BOT_TOKEN=
TELEGRAM_CHAT_ID=
```

| Variable | Default | Purpose |
|---|---|---|
| `ADMIN_TOKEN` | required | Admin login, also the way back in if accounts are locked out; at least 16 characters (`openssl rand -hex 32`). A session lasts 30 days, then you sign in again |
| `GIT_REPO_URL` | none | Repository to watch; without it nothing is polled |
| `WORK_DIR` | `/data` | Where it is cloned |
| `STATE_DIR` | `$WORK_DIR/.git-compose` | Where the agent keeps its database (`state.db`, the deploy history: the last 50 per service). Deleting it loses the history, pending retries, rollback pauses, the record of containers you stopped on purpose, the last deployed files (for the diff) and action runs; services are then treated as new. To back it up while the agent runs, use `docker exec git-compose-agent git-compose-server backup /data/state-backup.db` (see [Backing up the agent's state](./backup-state.md)) |
| `POLL_INTERVAL` | `300` | Seconds between checks |
| `SSH_PRIVATE_KEY` | none | Key contents, instead of mounting `/root/.ssh/id_rsa` |
| `GIT_TOKEN` | none | Access token for an `https://` repository (read access is enough). Without it the container's Git credential helpers are used |
| `GIT_FOLLOW_FORCE_PUSHES` | `false` | When someone force-pushes the branch, reset the clone to it instead of stopping with "diverged". Services whose files differ are redeployed. Edits to tracked files in the work directory are lost |
| `METRICS_TOKEN` | none | Turns on `GET /api/v1/metrics` for Prometheus (at least 16 characters); send it as a bearer token. Without it the endpoint does not exist |
| `GIT_USERNAME` | `x-access-token` | User name sent with the token. GitHub, GitLab and Gitea accept any non-empty one |
| `SSH_KNOWN_HOSTS` | none | `known_hosts` lines; without them host keys are **not verified** |
| `BW_HOST` | none | Vault URL |
| `BW_CLIENTID`, `BW_CLIENTSECRET`, `BW_PASSWORD` | none | Vault login |
| `BW_SESSION` | none | An already unlocked session |
| `BW_CA_FILE` | none | CA certificate for a self-signed vault (path in the container) |
| `BW_INSECURE_TLS` | `false` | Skips TLS verification of the vault |
| `TELEGRAM_BOT_TOKEN`, `TELEGRAM_CHAT_ID` | none | Notifications; both are needed |
| `NOTIFY_URL` | none | Also sends notifications to this URL: see [Notifications](./notifications.md) |
| `NOTIFY_FORMAT` | `json` | `json`, `slack`, `discord`, `ntfy` or `gotify` |
| `WEBHOOK_SECRET` | none | Turns on the [push webhook](#push-webhook); at least 16 characters |
| `OIDC_ISSUER`, `OIDC_CLIENT_ID`, `OIDC_CLIENT_SECRET`, `PUBLIC_URL` | none | Sign-in through an OIDC provider; see [Users, roles and OIDC](./users-and-oidc.md) |
| `OIDC_ADMIN_GROUP`, `OIDC_OPERATOR_GROUP`, `OIDC_VIEWER_GROUP`, `OIDC_DEFAULT_ROLE` | none | Which groups give which role |
| `OIDC_GROUPS_CLAIM`, `OIDC_SCOPES`, `OIDC_NAME`, `OIDC_LOCAL_LOGIN` | `groups`, `openid email profile`, `SSO`, `true` | Provider details, the button's name, and whether the password form is shown |
| `COOKIE_SECURE` | `false` | Set `true` behind HTTPS |
| `PORT` | `8000` | Listening port |
| `STATIC_DIR` | `static` | Dashboard files |
| `RUST_LOG` | `info` | Log level |

For GitHub's `SSH_KNOWN_HOSTS` lines, see
[GitHub's SSH key fingerprints](https://docs.github.com/en/authentication/keeping-your-account-and-data-secure/githubs-ssh-key-fingerprints).

## 2. Run

```yaml
services:
  git-compose-agent:
    image: ghcr.io/joconh/gitcompose:1.5.1   # or :latest for the newest release
    container_name: git-compose-agent
    restart: unless-stopped
    stop_grace_period: 1h
    # The image already checks GET /api/v1/health; `docker ps` shows the result.
    ports:
      - "8000:8000"
    env_file: .env
    volumes:
      - /var/run/docker.sock:/var/run/docker.sock
      - ${HOME}/.ssh/id_rsa:/root/.ssh/id_rsa:ro
      - git-compose-data:/data

volumes:
  git-compose-data:
```

```bash
docker compose up -d
```

With `docker run`, the equivalent of `stop_grace_period: 1h` is
`--stop-timeout=3600`.

- **Keep the long stop timeout.** On stop, the agent finishes running deploys and
  migrations. Docker's default of 10 seconds would kill it in the middle.
- **Keep this file out of the repository the agent watches.** Deploying itself,
  it would wait for a deploy that is waiting for it to stop.
- The Docker socket gives the agent full control of the host. Do not expose the
  dashboard to the internet without HTTPS and a strong token.

## 3. Check

Open `http://<server>:8000`, log in with `ADMIN_TOKEN` and press **Force Sync**.
The status card shows the latest commit. `docker logs git-compose-agent` shows
any problem.

The first clone deploys nothing. Use **Redeploy** for each service you want
started, or push a change.

## Next

[Add a service](./adding-service.md) or set up a [reverse proxy](./reverse-proxy.md).

## Push webhook

Polling is the fallback; with a webhook the agent syncs as soon as you push.
Set `WEBHOOK_SECRET` (at least 16 characters, for example `openssl rand -hex 32`)
and restart. Without it the endpoint does not exist.

In GitHub, open the repository's **Settings, Webhooks, Add webhook**:

- **Payload URL**: `https://your.host/api/v1/webhook`
- **Content type**: `application/json`
- **Secret**: the value of `WEBHOOK_SECRET`
- **Events**: just the push event

Gitea is set up the same way. In GitLab (**Settings, Webhooks**) put the URL, set
**Secret token** to the value of `WEBHOOK_SECRET` and tick **Push events**. GitLab
sends the secret itself in `X-Gitlab-Token` instead of signing the body, so use
HTTPS.

- The body must be signed with the secret (`X-Hub-Signature-256`, or Gitea's
  `X-Gitea-Signature`), or GitLab's `X-Gitlab-Token` must equal it; anything else gets `401` and starts nothing.
- There is no session: the signature is the only credential, so the agent must
  be reachable from the Git host, through your [reverse proxy](./reverse-proxy.md).
- A push starts a sync and the answer comes at once (`202`). Several pushes in
  a row share one waiting sync. A ping, and events other than a push, are
  answered with `200` and do nothing.
- A push to another branch also starts a sync, which finds nothing new.
- Polling keeps running, so a missed webhook costs at most one `POLL_INTERVAL`.

## Changed config files

When a commit changes a file in a service's directory other than
`docker-compose.yml`, for example a mounted `nginx.conf`, the agent recreates
that service's containers. Compose alone would leave them running with the old
file. A commit that only changes `docker-compose.yml` is deployed as before,
and Compose recreates what the new definition needs. If a deploy that had to
recreate fails, its retries recreate too.

## Failed deploys

A deploy that fails is tried again after 1 minute, then 2, 4, 8 and 16: six
attempts in all, and a notification says when the next one is. A retry still
waiting when the agent stops runs after the next start. A deploy that
succeeds ends the sequence; one that fails again, whatever started it, counts
as the next attempt. After the last attempt the agent gives up until the
service is deployed again.

Every attempt is kept in the history with the commit, what started it, the
result and the output of `docker compose`, from which secrets have been
removed.
