# HTTP API

All routes are under `/api/v1`. The full description, with message shapes, is
printed by:

```bash
git-compose-server openapi
```

## Authentication

`POST /session` with `{"token": "<ADMIN_TOKEN>"}` returns an HttpOnly cookie that
every other route needs. Sessions are held in memory, so a restart ends them.

```bash
curl -c jar -H 'content-type: application/json' \
  -d '{"token":"..."}' http://localhost:8000/api/v1/session
curl -b jar http://localhost:8000/api/v1/services
```

## Routes

| Method and path | Purpose |
|---|---|
| `GET /health` | Liveness check; needs no session |
| `POST`, `GET`, `DELETE /session` | Log in, check, log out |
| `GET /status` | Agent version, last sync and commit |
| `POST /sync` | Sync now |
| `POST /sync/preview` | Fetches and says what a sync would do, without doing it: `{up_to_date, from, to, rewritten, services: [{name, action, files}]}`. `action` is `deploy`, `recreate`, `new`, `removed`, `held_manual` or `held_paused`. Moves neither the branch nor the files; `422` if the repository is not cloned yet or has diverged |
| `GET /metrics` | Prometheus text format; needs no session, only `Authorization: Bearer <METRICS_TOKEN>`, and exists only when `METRICS_TOKEN` is set |
| `POST /webhook` | Push webhook from the Git host; needs no session, only a signed body, and exists only when `WEBHOOK_SECRET` is set. Answers `202` at once, `401` for a bad signature |
| `GET /services` | Services and their container state |
| `GET /sync/services` | Sync state of each service (`synced`, `out_of_sync`, `failed`, `progressing` or `unknown`) its policy (`automatic` or `manual`), `secrets_changed` (the configuration differs though nothing in Git changed), and `paused_at`, the commit it is held at after a rollback or `null` |
| `GET /images/updates` | Services running an image the registry has since replaced: `[{service, images}]`. Answers are cached for 6 hours |
| `POST /services/{name}/deployments` | Deploy |
| `POST /services/{name}/rollback` | Deploy the files of an earlier successful deploy (`{"commit": "<hash>"}`) and pause the service. `422` for a commit it was not deployed at |
| `POST /services/{name}/resume` | End the pause and deploy what Git has now |
| `GET /services/{name}/deploys` | Deploy history, newest first |
| `GET /services/{name}/diff` | The compose file in Git against the last deployed one |
| `GET /services/{name}/containers` | Containers |
| `GET /services/{name}/files` | Configuration files, as stored in Git |
| `GET /services/{name}/secrets` | Which placeholders resolve; never the values |
| `GET /services/{name}/backups` | Migration backups |
| `DELETE /services/{name}/backups/{backup}` | Delete one |
| `GET /services/{name}/actions` | The actions of the service's `actions.yml`: `name`, `icon`, `color`, `confirm`, `description`. Never the command. `[]` without the file, `422` for an invalid one |
| `POST /services/{name}/actions/{action}` | Run the action of that name. `200` with `{action, started_at, finished_at, outcome, output}`; a command that fails has `outcome` `failed` |
| `GET /services/{name}/actions/runs` | The latest runs, newest first |
| `POST /containers/{id}/{action}` | `start`, `stop` or `restart` |
| `GET /containers/{id}/logs` | WebSocket: log text |
| `GET /containers/{id}/stats` | WebSocket: `{cpu, memory, memory_limit}` |
| `GET /system/usage` | Docker disk usage |
| `POST /system/prune` | Prune; waits for running deploys and holds new ones back meanwhile. `{"include_volumes": true}` also deletes volumes |

State changes finish even if the client disconnects.

## Errors

```json
{ "error": { "code": "not_found", "message": "Service x not found" } }
```

| Status | Meaning |
|---|---|
| 401 | No valid session |
| 403 | `Origin` does not match `Host` |
| 404 | No such route or resource |
| 422 | The request cannot be carried out as given |
| 502 | Docker, Git, the vault or Compose failed |
| 503 | The agent is shutting down |
