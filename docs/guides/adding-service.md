# Adding a service

## 1. Create a directory

Any directory of the repository that contains a file named `docker-compose.yml`
is a service, named after the directory. Compose uses that name, lowercased, as
the project name.

```
your-services/
├── existing-service/
│   └── docker-compose.yml
└── my-app/
    └── docker-compose.yml
```

## 2. Use secrets

Write `<bw:ITEM:FIELD>` where a value belongs:

- `ITEM`: the name or id of the vault item.
- `FIELD`: `username`, `password` or the name of a custom field.

```yaml
services:
  app:
    image: my-app:1
    environment:
      DB_USER: "<bw:app-my-app-db:username>"
      DB_PASSWORD: "<bw:app-my-app-db:password>"
      API_KEY: "<bw:app-my-app:api_key>"
```

- Placeholders are read from `docker-compose.yml` only.
- **Secrets are passed exactly as stored.** Quotes, `#`, `$`, line breaks and
  non-ASCII characters all arrive unchanged; do not escape anything. A `$$`
  in the vault now stays `$$`.
- The compose file given to Docker holds only `${GIT_COMPOSE_SECRET_n}`
  references; the values are set as environment variables for that one
  `docker compose` run.
- Do not put a `$` directly in front of a placeholder.
- If any placeholder cannot be resolved, nothing is deployed.
- Injected values are visible to anyone who can run `docker inspect`.

## 3. Push

```bash
git add my-app
git commit -m "Add my-app"
git push
```

The agent deploys it with `docker compose up -d --remove-orphans` at its next
check, or when you press **Force Sync**. A change to any file in the directory
redeploys the service.

If the deploy fails, fix the cause and press **Redeploy**: a commit that was
already pulled is not retried.

## Removing a service

Deleting the directory does **not** stop its containers by default. The agent
tells you once that they still run (Telegram, if set up). To have it take them
down, opt in on any service of the compose file, before you delete the
directory:

```yaml
services:
  app:
    labels:
      gitcompose.prune: "true"
```

Then, at the next sync after the delete, the agent runs
`docker compose -p my-app down --remove-orphans`. **Volumes are never removed**,
so the data stays on the server; remove it yourself when you are sure. If the
`down` fails, you are told and it is tried again at the next sync.

The agent reads the label from the compose file of the last successful deploy,
so a service that was never deployed is never pruned. Renaming a directory
counts as deleting the old one.

## Hold a service back: manual sync

By default a service is redeployed when its files change in Git. To deploy it
only when you ask, add a label to any service of its compose file, like the
other `gitcompose.*` labels:

```yaml
services:
  app:
    image: myapp:1
    labels:
      gitcompose.sync: manual   # or "automatic", the default
```

- A change in Git then shows the service as **Out of sync**, and nothing is
  deployed. The service card and its page carry a **Manual** badge.
- Press **Redeploy** on the service to deploy what Git has now. **Force Sync**
  and the webhook only pull and then follow the label, so they hold it back too.
- The project is deployed as a whole, so one `manual` anywhere in the file makes
  the whole service manual.
- A value that is not `automatic` or `manual` counts as `manual`, so a typo
  never deploys something you meant to hold back.

## Repair drift: self-heal

By default a container that someone changed or removed on the server only shows
as **Out of sync**. To have the agent deploy the service again by itself, opt
in:

```yaml
services:
  app:
    labels:
      gitcompose.self_heal: "true"
```

- It runs after each sync, so within one poll interval.
- It repairs what no longer matches Git: a changed or removed container, or one
  that stopped by itself. A container that exited with code 0 with the
  configuration Git asks for (a migration or seed job) counts as done, not
  drifted; one that exited with an error does not. A change to a secret in the vault counts too, because
  it changes what Compose would deploy.
- A container you stop from the dashboard is left alone, until you start it
  again.
- A `manual` service is never healed.
- If the repair fails, the usual retries take over; it is not tried again on
  every pass. The deploy shows in **History** as `heal`.

## Roll back a service

A deploy broke something and the fix is not ready? Open the service, go to
**History** and press **Roll back** on an earlier successful deploy.

- The agent deploys the files of that service **as they were at that commit**,
  compose file and mounted files included. The rest of the repository is
  untouched.
- The service is then **paused**: nothing deploys it by itself, not a sync, not
  the webhook, not self-heal, not a retry. The card shows **Paused at `abc1234`**.
- Press **Resume** when the fix is in Git. The agent deploys what Git has now and
  manages the service again. **Redeploy** also deploys what Git has now but
  keeps the pause.
- Only a commit the service was successfully deployed at can be chosen, and
  only among its last 50 deploys.
- If the rollback itself fails, the service stays paused, so that no retry puts
  the broken version back. Roll back again, or resume it.
- The old files run from a copy kept in the state directory
  (`<STATE_DIR>/rollback/<service>`), not from the Git work tree, and only
  Git-tracked files are in it. If the compose file uses a relative bind mount
  (`./data`) or an `env_file` (`.env`) that is not in that copy, the rollback is
  refused and names the files, so that the service does not start with an empty
  data directory. A tracked file that is mounted (`./nginx.conf`) is fine.

## Deploy order and hooks

**Order.** When one sync deploys several services, `gitcompose.after` names the
services (directories) that go first, separated by commas:

```yaml
services:
  api:
    image: myapi:1
    labels:
      gitcompose.after: "db, cache"
```

It only orders: a service that failed does not stop the ones after it, and a
name that is not deployed in this sync forces nothing. A cycle is not an error;
each service is still deployed once.

**Hooks.** A command can run before or after the deploy, in a fresh container
of the service that carries the label (`docker compose run --rm --no-deps`):

```yaml
services:
  app:
    image: myapp:1
    labels:
      gitcompose.pre_deploy: "php artisan migrate --force"
      gitcompose.post_deploy: "sh -c 'php artisan cache:clear && echo done'"
```

- It runs with the service's image, environment and mounts, and with its
  secrets. The container is removed afterwards. Nothing runs on the agent's own
  host.
- The command is split into words, with quotes as in a shell, but **no shell
  runs**: use `sh -c '...'` for pipes or variables.
- A failing `pre_deploy` stops the deploy, so `up` is not run. A failing
  `post_deploy` marks the deploy as failed, though the containers are already
  up. Either way the usual retries apply, and the output is in **History**.
- A hook that runs longer than 10 minutes is stopped and counts as failed.
- The `pre_deploy` of a service runs before its image is pulled by `up`, so it
  uses the image already on the server on the first deploy of a new version.
  Pull it in the hook's own service if it must be the new one.

## What the dashboard flags

Two badges on a service say something is worth a look. Neither deploys anything.

- **Secret changed.** The service is out of sync, but its compose file in Git is
  the one last deployed and none of its files changed. What is left is a value
  that comes from outside, most likely a secret you changed in the vault.
  Press **Redeploy** to apply it, or turn on `gitcompose.self_heal` to have it
  applied by itself.
- **Update available.** The registry now gives the image tag (for example
  `nginx:1.27` or `postgres:17`) another digest than the copy on the server.
  Redeploy does not pull a tag it already has; run `docker compose pull` on the
  server, or use `gitcompose.pre_deploy` on a service that pulls it.

The agent asks each registry at most once every 6 hours per image (once every
15 minutes after a failure), through the Docker daemon, so a private registry
works if the daemon is logged in to it. Images pinned by digest (`image@sha256:…`)
or named with a variable are not checked.
