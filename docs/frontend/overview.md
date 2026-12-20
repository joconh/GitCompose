# Dashboard

Vue 3, TypeScript, Pinia, Vue Router and Tailwind, built with Vite. The layers and
their import rules are in [Code architecture](../architecture/hexagonal.md).

| Path in `frontend/src/` | Contents |
|---|---|
| `domain/` | Types; filtering, sorting and formatting rules |
| `application/ports.ts` | What the UI needs from outside |
| `application/useCases.ts` | Operations that combine port calls |
| `adapters/http/apiV1.ts` | The HTTP API; `schema.d.ts` is generated |
| `adapters/ws/streams.ts` | Log and stats WebSockets |
| `ui/` | `views/`, `components/`, `stores/`, `composables/` |
| `main.ts` | Chooses the adapters and provides them to the UI |

Components get adapters through `useGateways()`, so tests pass in-memory fakes
(`ui/__tests__/fakes.ts`).

## Pages

- Sign-in: username and password, the admin token, and "Sign in with ..." when OIDC is on. A person with a temporary password sees only the password change. Admins get **Users** and **Audit log** in the top bar; buttons a role cannot use are hidden.
- `/`: status with **Force Sync** and **Preview** (what the next sync would deploy, without deploying), service list with search, filters and sorting, maintenance.
- `/service/:name`: tabs for containers, secrets, backups (only with migrations
  enabled), actions (only if the service has an `actions.yml`), files and logs (the logs have a **Text view** for screen readers, selection and search).

The login form replaces both until there is a session.

## Changing the API

Run `npm run api:types` and commit `schema.d.ts`; CI checks that it is current.
