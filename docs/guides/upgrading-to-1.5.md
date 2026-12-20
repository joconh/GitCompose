# Upgrading to 1.5

From 1.4.x. Nothing has to change for an install that keeps using `ADMIN_TOKEN`.

## New

- **Users and roles** (viewer, operator, admin), local accounts with passwords
  and an audit log ([guide](./users-and-oidc.md)).
- **Sign-in through OIDC** ([guide](./users-and-oidc.md#signing-in-through-oidc)).
- Secrets encrypted in Git with SOPS and age ([guide](./secrets-in-git.md)).
- Notifications to Slack, Discord, ntfy, Gotify or any URL, with `NOTIFY_URL`
  ([guide](./notifications.md)).
- **Preview** of what the next sync would deploy (`POST /api/v1/sync/preview`).
- A **Text view** of the logs, and a dialog that keeps focus.
- Signing out closes the log and stats streams.

## Changes to know

- `GET /api/v1/session` now answers `200` with `{username, role, source,
  must_change}` instead of `204`. `POST /api/v1/session` also takes
  `{username, password}`. Scripts that only check the status code of the sign-in
  are not affected; one that expected `204` from `GET /session` is.
- Everything that signs in with the admin token is an administrator, as before.
  A viewer or operator account cannot do what an administrator can: Force Sync
  and Preview are for operators and above; the system prune, deleting
  migration backups, users and the audit log are for administrators.
- The state database gets two tables (`users`, `audit`). Back it up as before
  ([guide](./backup-state.md)); it now also holds password hashes. A 1.5 database
  does not open in 1.4.
- Up to 500 sessions are kept (it was 50), since there can be several people.
