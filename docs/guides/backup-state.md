# Backing up the agent's state

The agent keeps one SQLite database, `state.db`, in `STATE_DIR` (by default
`$WORK_DIR/.git-compose`). It holds the deploy history, pending retries,
rollback pauses, the containers you stopped on purpose, the last deployed files
(for the diff) and action runs. Everything else comes from Git, so losing it is
not fatal, but services are then treated as new: pauses are forgotten and a
rollback in progress resumes normal sync.

## Making a copy

```bash
docker exec git-compose-agent git-compose-server backup /data/state-backup.db
```

The command takes a consistent copy while the agent runs. It writes a single file
(readable only by its owner), never overwrites one, and reads the same `STATE_DIR`
and `WORK_DIR` as the agent. Move the copy off the host as you would any backup,
for example from a cron job on the host:

```bash
docker exec git-compose-agent git-compose-server backup /data/state-$(date +%F).db
```

Old copies are not removed for you.

## Restoring

1. Stop the agent: `docker compose stop git-compose-agent`.
2. Put the copy in place as `state.db` in `STATE_DIR`, and delete the `state.db-wal`
   and `state.db-shm` files next to it if there are any.
3. Start the agent again.

The database format is upgraded when the agent starts. A copy made by a newer
version may not open in an older one, so restore into the same version or a newer one.
