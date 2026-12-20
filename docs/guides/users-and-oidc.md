# Users, roles and OIDC

Until now one `ADMIN_TOKEN` opened the dashboard for everybody. Now each person
can have their own account, with a role, and sign in with a password or through
an identity provider (OIDC: Keycloak, Authentik, Google, Entra ID and so on).
Everything they change is recorded.

Nothing changes for an existing install: the admin token keeps working, and
accounts only exist once an administrator creates them.

## Roles

| Role | Can |
|---|---|
| **viewer** | See the status, the services and their sync state, the containers, the deploy history and the image-update flags |
| **operator** | Also read logs, files, the secret audit and diffs; Force Sync and Preview; deploy, roll back and resume; start, stop and restart containers; run custom actions |
| **admin** | Also prune the system, delete migration backups, manage users and read the audit log |

Roles apply to every service. There is no per-service access. A viewer cannot
read logs, files or the secret audit because they can show secrets.

The dashboard hides what a role cannot use, but the server is what enforces it:
calling the API directly gets a `403`.

## Local accounts

1. Sign in with the admin token (`ADMIN_TOKEN`), open **Users** at the top of
   the dashboard and add a user: a name, a temporary password of at least 12
   characters, and a role.
2. Give the person the name and the temporary password. At their first
   sign-in they must choose their own password before anything else opens.
3. From then on they sign in with their username and password. The sign-in page
   keeps a link to **Use the admin token**.

Administrators can change a role, disable or delete a user, and set a new
temporary password. Each of these ends the person's open sessions (and the log
streams those sessions had open). The last enabled administrator cannot be
deleted, disabled or demoted.

Passwords are stored as Argon2id hashes in `state.db`. Failed sign-ins are
handled one at a time, each after a pause, and give the same answer whatever was
wrong. Changing your own password signs your other sessions out.

The **admin token** signs in as the built-in user `admin-token`, an administrator.
It is the way back in if every account is locked out, so keep it safe even once
people have accounts. It appears in the audit log under that name.

## Signing in through OIDC

Register git-compose with your provider as a **confidential web client** that
uses the authorization code flow, with this redirect URL:

```
https://your.host/api/v1/oidc/callback
```

Then set:

| Variable | Default | Meaning |
|---|---|---|
| `OIDC_ISSUER` | none | The provider's issuer URL. Turns OIDC on. Must be `https://` |
| `OIDC_CLIENT_ID`, `OIDC_CLIENT_SECRET` | none | The client's credentials |
| `PUBLIC_URL` | none | How people reach git-compose, for the redirect: `https://your.host` |
| `OIDC_ADMIN_GROUP`, `OIDC_OPERATOR_GROUP`, `OIDC_VIEWER_GROUP` | none | The group names that give each role |
| `OIDC_DEFAULT_ROLE` | none | The role for people none of those groups match. Without it, they are refused |
| `OIDC_GROUPS_CLAIM` | `groups` | The claim that lists a person's groups |
| `OIDC_SCOPES` | `openid email profile` | Add what your provider needs for the groups claim (often `groups`) |
| `OIDC_NAME` | `SSO` | The button reads "Sign in with *name*" |
| `OIDC_LOCAL_LOGIN` | `true` | `false` hides the username and password form. The admin token still works |

At least one group variable or `OIDC_DEFAULT_ROLE` is required, or nobody could
sign in; the agent refuses to start otherwise.

How it works:

- The first time someone signs in, an account is **created for them** (OIDC users
  have no password). Their username comes from `preferred_username`, else their
  email, else the provider's id for them.
- Their role is worked out from their groups at **every** sign-in, taking the
  highest one that matches, so a change in the provider applies the next time
  they sign in (their open sessions keep the role they started with until they
  end). A person who stops matching any group is refused at the next sign-in,
  unless `OIDC_DEFAULT_ROLE` is set.
- An administrator can disable an OIDC user to refuse them whatever their groups say.
- The groups are read from the ID token, or from the provider's userinfo
  endpoint when the token has none.
- The ID token is checked: its signature against the provider's published keys
  (RS256 or ES256), its issuer, audience and expiry, and the nonce of this
  sign-in. The code exchange uses PKCE, and the browser is tied to the sign-in
  it started by a short-lived cookie.

If the provider cannot be reached or the person has no matching group, the
sign-in page shows why. Details go to the agent's log.

## The audit log

Admins read it in the dashboard (**Audit log**) or at `GET /api/v1/audit`. It
records, with who did it and whether it worked: every sign-in (and failed
attempt), and every change: Force Sync, deploys, rollbacks, resumes, container
and custom actions, prunes and all user changes. A request refused for lack of a
role is recorded as failed. Reading is not recorded. Passwords and tokens never
appear. The latest 10,000 entries are kept.

## Limits

- Roles are global; there is no per-service access.
- There is no password reset by email: an administrator sets a temporary one.
- OIDC was tested against a provider simulated in the tests, not against a real
  Keycloak, Authentik or Google. Check your provider and report what you find.
- Sessions live in memory: a restart signs everybody out.
- `state.db` and its backups now hold password hashes: protect them like the
  rest of the state.
- The metrics and webhook endpoints keep their own tokens and are not affected.
