# Database migrations

PostgreSQL cannot start on the data of another major version. When the image of
an opted-in container changes major version, up or down, the agent migrates the
data before deploying.

## Opt in

```yaml
services:
  postgres:
    image: postgres:17-alpine
    container_name: postgres
    labels:
      gitops.migration.enabled: "true"
      gitops.migration.driver: postgres
      gitops.migration.user: postgres                       # runs pg_dumpall
      gitops.migration.volume_path: /var/lib/postgresql/data
    environment:
      PGDATA: /var/lib/postgresql/data/pgdata
    volumes:
      - /srv/postgres:/var/lib/postgresql/data

  # In any compose file: stopped during the migration.
  api:
    labels:
      gitops.depends_on: postgres                           # the container name
```

- `volume_path` must be where the data volume is mounted.
- **`PGDATA` must be inside `volume_path`**, and not on another volume mounted
  deeper. Only that volume is swapped, so otherwise the agent refuses to migrate
  and changes nothing.
- **Set `PGDATA` explicitly.** The check looks at the running server. If the new
  image has a different default (PostgreSQL 18 changed it) and your file does not
  set `PGDATA`, the deploy after the migration looks somewhere else.
- `user` defaults to `postgres`. Labels may contain secret placeholders.

## What happens

1. Running containers labelled `gitops.depends_on` are stopped.
2. A temporary server of the new version starts on an empty directory.
3. `pg_dumpall` from the old server is restored into it.
4. The old server stops. Its directory is renamed to
   `<name>_bkp_YYYYMMDDHHMMSS` and the new one takes its place.
5. Dependents are started and the service is deployed.

If a step fails, the original data stays in place, dependents are restarted, the
deploy is aborted and you are notified.

## Limits

- **There is downtime** for dependents and for the database.
- Writes made during the dump by clients **without** `gitops.depends_on` are lost.
- You need free disk space for a second copy.
- Extensions must exist in the new image.
- Only the `postgres` driver exists.
- Take your own backup before a major upgrade.

## Backups

The service's **Backups** tab lists and deletes the old directories. They are
never removed automatically. To roll back, change the image tag back, which
migrates the current data down, or restore a directory by hand with the database
stopped.

## If it was interrupted

After a crash, `docker kill` or a power cut, check before deploying again: stopped
dependents, a leftover `<name>_green_migration` container, and the `_bkp_` and
`_migration_temp` directories next to the data directory.
