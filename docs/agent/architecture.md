# How the agent works

For the code layout, see [Code architecture](../architecture/hexagonal.md).

## Sync

Every `POLL_INTERVAL` seconds, and on **Force Sync** (**Preview** fetches and lists what the next sync would deploy, without applying it):

1. Clone the repository if the work directory has none. Nothing is deployed.
2. Otherwise fetch and fast-forward. A diverged clone (after a force push) is reported, never merged, unless
   `GIT_FOLLOW_FORCE_PUSHES=true`, which resets the clone to the upstream.
3. Redeploy each service whose directory holds a changed file.

Only one sync runs at a time.

## Deploy

One deploy per service runs at a time.

1. Resolve every secret placeholder; stop if one is missing.
2. Check whether a [database migration](../guides/database-migrations.md) is
   needed and run it.
3. `docker compose up -d --remove-orphans`. With secrets, the file is rewritten
   to `docker-compose-tmp-<pid>-<n>.yml` (readable only by its owner, removed afterwards)
   with each placeholder replaced by `${GIT_COMPOSE_SECRET_n}`. The values are
   set as environment variables of that one `docker compose` process, so they are
   never written to disk and Compose cannot reinterpret them. Compose also
   gets only a short list of variables from the agent (`PATH`, `HOME`, `DOCKER_*`,
   `COMPOSE_*`, proxy and locale ones), so the agent's own settings such as
   `PORT` or `ADMIN_TOKEN` never reach a service's `${...}` interpolation.

## Shutdown

On `SIGTERM` or `SIGINT` the agent refuses new deploys (`503`, plus a
notification naming the service), waits for the running ones and exits. A second
signal exits at once.

## Service status

From the service's containers, in this order of priority: `unhealthy`,
`restarting`, `partial`, `running`, `stopped`. `unknown` when Docker cannot be
read.

## External systems

| System | How |
|---|---|
| Docker | Engine API (`bollard`) |
| Compose | `docker compose` |
| Git | `libgit2` |
| Vault | `bw` command line |
| Host directories | Short lived `alpine` containers |
| Telegram | Bot API |
| Slack, Discord, ntfy, Gotify, JSON | One POST to `NOTIFY_URL` |
