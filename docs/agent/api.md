# HTTP API

All routes are under `/api/v1`. The full description, with message shapes, is
printed by:

```bash
git-compose-server openapi
```

## Authentication

`POST /session` with `{"token": "<ADMIN_TOKEN>"}` (an administrator) or
`{"username": "...", "password": "..."}` returns an HttpOnly cookie that every
other route needs. Sessions are held in memory, so a restart ends them, and they
expire after 30 days. Through OIDC the browser is redirected instead
(`GET /oidc/login`).

Each route needs a role: **viewer**, **operator** or **admin** (each includes the
ones before). A route above your role answers `403`; a user who must still
replace a temporary password gets `403` with the code `password_change_required`
everywhere but `GET`/`DELETE /session` and `POST /account/password`. See
[Users, roles and OIDC](../guides/users-and-oidc.md) for what each role can do.

```bash
curl -c jar -H 'content-type: application/json' \
  -d '{"token":"..."}' http://localhost:8000/api/v1/session
curl -b jar http://localhost:8000/api/v1/services
```

## Routes

| Method and path | Role | Purpose |
|---|---|---|
| `GET /health` | public | Liveness check; needs no session |
| `POST /session` | public | Log in, with the admin token or a username and password |
| `DELETE /session` | viewer | Log out |
| `GET /session` | viewer | Check the session, and who is signed in: `{username, role, source, must_change}` |
| `GET /auth/config` | public | Public. What the sign-in page offers: `{users, password_login, oidc: {name} \| null}` |
| `GET /oidc/login`, `GET /oidc/callback` | public | Public; only with `OIDC_ISSUER`. Redirect to the provider and back |
| `POST /account/password` | viewer | Your own password: `{current, new}`. Ends your other sessions |
| `GET`, `POST /users` | admin | Admin. List users; create one with a temporary password: `{username, password, role}` |
| `PATCH`, `DELETE /users/{id}` | admin | Admin. `{role?, disabled?}`; delete. Both end the user's sessions. The last administrator is kept |
| `POST /users/{id}/password` | admin | Admin. A temporary password: `{password}` |
| `GET /audit` | admin | Admin. The latest 500 entries: `{at, actor, action, target, outcome}` |
| `GET /status` | viewer | Agent version, last sync and commit |
| `POST /sync` | operator | Sync now |
| `POST /sync/preview` | operator | Fetches and says what a sync would do, without doing it: `{up_to_date, from, to, rewritten, services: [{name, action, files}]}`. `action` is `deploy`, `recreate`, `new`, `removed`, `held_manual` or `held_paused`. Moves neither the branch nor the files; `422` if the repository is not cloned yet or has diverged |
| `GET /metrics` | public | Prometheus text format; needs no session, only `Authorization: Bearer <METRICS_TOKEN>`, and exists only when `METRICS_TOKEN` is set |
| `POST /webhook` | public | Push webhook from the Git host; needs no session, only a signed body, and exists only when `WEBHOOK_SECRET` is set. Answers `202` at once, `401` for a bad signature |
| `GET /services` | viewer | Services and their container state |
| `GET /sync/services` | viewer | Sync state of each service (`synced`, `out_of_sync`, `failed`, `progressing` or `unknown`) its policy (`automatic` or `manual`), `secrets_changed` (the configuration differs though nothing in Git changed), and `paused_at`, the commit it is held at after a rollback or `null` |
| `GET /images/updates` | viewer | Services running an image the registry has since replaced: `[{service, images}]`. Answers are cached for 6 hours |
| `POST /services/{name}/deployments` | operator | Deploy |
| `POST /services/{name}/rollback` | operator | Deploy the files of an earlier successful deploy (`{"commit": "<hash>"}`) and pause the service. `422` for a commit it was not deployed at |
| `POST /services/{name}/resume` | operator | End the pause and deploy what Git has now |
| `GET /services/{name}/deploys` | viewer | Deploy history, newest first |
| `GET /services/{name}/diff` | operator | The compose file in Git against the last deployed one |
| `GET /services/{name}/containers` | viewer | Containers |
| `GET /services/{name}/files` | operator | Configuration files, as stored in Git |
| `GET /services/{name}/secrets` | operator | Which placeholders resolve; never the values |
| `GET /services/{name}/secrets/files` | operator | Each `*.sops.env` file of the service, whether it decrypts (`error` says why not), and its variable names with `used`, whether the compose file reads them; never the values |
| `GET /services/{name}/backups` | viewer | Migration backups |
| `DELETE /services/{name}/backups/{backup}` | admin | Delete one |
| `GET /services/{name}/actions` | operator | The actions of the service's `actions.yml`: `name`, `icon`, `color`, `confirm`, `description`. Never the command. `[]` without the file, `422` for an invalid one |
| `POST /services/{name}/actions/{action}` | operator | Run the action of that name. `200` with `{action, started_at, finished_at, outcome, output}`; a command that fails has `outcome` `failed` |
| `GET /services/{name}/actions/runs` | operator | The latest runs, newest first |
| `POST /containers/{id}/{action}` | operator | `start`, `stop` or `restart` |
| `GET /containers/{id}/logs` | operator | WebSocket: log text |
| `GET /containers/{id}/stats` | viewer | WebSocket: `{cpu, memory, memory_limit}` |
| `GET /system/usage` | viewer | Docker disk usage |
| `POST /system/prune` | admin | Prune; waits for running deploys and holds new ones back meanwhile. `{"include_volumes": true}` also deletes volumes |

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
