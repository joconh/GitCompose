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
      gitcompose.migration.enabled: "true"
      gitcompose.migration.driver: postgres
      gitcompose.migration.user: postgres                       # runs pg_dumpall
      gitcompose.migration.volume_path: /var/lib/postgresql/data
    environment:
      PGDATA: /var/lib/postgresql/data/pgdata
    volumes:
      - /srv/postgres:/var/lib/postgresql/data

  # In any compose file: stopped during the migration.
  api:
    labels:
      gitcompose.depends_on: postgres                           # the container name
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

1. Running containers labelled `gitcompose.depends_on` are stopped, and so is every
   other running container of the same Compose project (a worker without the label
   would otherwise write after the dump and lose that data).
2. A temporary server of the new version starts on an empty directory.
3. `pg_dumpall` from the old server is restored into it.
4. The old server stops. Its directory is renamed to
   `<name>_bkp_YYYYMMDDHHMMSS` and the new one takes its place.
5. Dependents are started and the service is deployed.

If a step fails, the original data stays in place, dependents are restarted, the
deploy is aborted and you are notified.

## Limits

- **There is downtime** for dependents and for the database.
- Writes made between the dump and the swap by clients **outside the project**
  (another stack, a tool on your laptop) are lost, because the agent does not
  know about them. Stop them first, or label their containers with
  `gitcompose.depends_on`.
- You need free disk space for a second copy.
- Extensions must exist in the new image.
- Only the `postgres` driver exists.
- Take your own backup before a major upgrade.

## Backups

The service's **Backups** tab lists and deletes the old directories. They are
never removed automatically. To roll back, change the image tag back, which
migrates the current data down, or restore a directory by hand with the database
stopped.

## Disk space

Before stopping anything, the agent checks that the filesystem holds a second
copy of the data plus 20%. If not, the migration is refused and the error states
how much is needed and how much is free.

## If it was interrupted

After a crash, `docker kill` or a power cut, the next deploy of the service
repairs what was left, before starting it, and sends a notification:

- The data directory is missing and `<name>_migration_temp` exists: the swap was
  cut between its two renames. The new data is complete, so it is moved into
  place.
- The data directory is missing, there is no temporary directory, and a `_bkp_`
  directory exists: the newest backup is moved back.
- The data directory is intact and a temporary directory exists: the copy was
  unfinished. The temporary directory and the `_green_migration` container are
  removed, and the migration runs again if it is still needed.

If a repair fails, the deploy stops with the error and nothing is started.
Dependents stopped by the migration are started again by the next deploy.
