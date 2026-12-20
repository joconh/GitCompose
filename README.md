# Git-Compose

A self-hosted GitOps agent for Docker Compose. It watches a Git repository of
compose files, fills in secrets from Bitwarden or Vaultwarden, deploys what
changed and shows the result in a web dashboard.

## Features

- **GitOps**: the repository is polled and changed services are redeployed.
- **Secrets**: `<bw:ITEM:FIELD>` placeholders are filled in at deploy time from
  Bitwarden or Vaultwarden, or keep them [encrypted in Git with SOPS and age](./docs/guides/secrets-in-git.md).
- **Dashboard**: status, containers, live logs and CPU/memory, files, secret audit.
- **PostgreSQL major upgrades and downgrades**: dump and restore into a new
  server, keeping the old data directory as a backup. See the
  [migration guide](./docs/guides/database-migrations.md), including its limits.
- **Users and roles**: accounts with passwords or sign-in through OIDC, three roles (viewer, operator, admin) and an audit log. [Guide](./docs/guides/users-and-oidc.md).
- **Notifications** through Telegram, and [Slack, Discord, ntfy, Gotify or a URL of your own](./docs/guides/notifications.md).
- **Maintenance**: Docker disk usage and pruning.

> **Security.** The agent controls Docker through the Docker socket, which is
> full control of the host, and holds your vault credentials. Keep the dashboard
> behind HTTPS and a strong `ADMIN_TOKEN`, and read [SECURITY.md](./SECURITY.md).

## Getting started

Follow the [quickstart](./docs/guides/quickstart.md). You need Docker, a Git
repository with your services, and a Bitwarden or Vaultwarden account.

Upgrading from 0.x? Read [Upgrading to 1.0](./docs/guides/upgrading-to-1.0.md).
Upgrading from 1.3? Read [Upgrading to 1.4](./docs/guides/upgrading-to-1.4.md).

## Documentation

The same guides, with screenshots, are on the [website](https://joconh.github.io/GitCompose/).

- [Roadmap](./ROADMAP.md)
- [Quickstart](./docs/guides/quickstart.md)
- [Adding a service](./docs/guides/adding-service.md)
- [Secrets in Git with SOPS](./docs/guides/secrets-in-git.md)
- [Users, roles and OIDC](./docs/guides/users-and-oidc.md)
- [Notifications](./docs/guides/notifications.md)
- [Keeping images up to date](./docs/guides/keeping-images-updated.md) (Renovate, Dependabot, Diun)
- [Custom actions](./docs/guides/custom-actions.md)
- [Database migrations](./docs/guides/database-migrations.md)
- [Reverse proxy](./docs/guides/reverse-proxy.md)
- [Monitoring with Prometheus](./docs/guides/monitoring.md)
- [Backing up the agent's state](./docs/guides/backup-state.md)
- [Checking the vault connection](./docs/guides/checking-the-vault.md)
- [How the agent works](./docs/agent/architecture.md)
- [HTTP API](./docs/agent/api.md)
- [Code architecture](./docs/architecture/hexagonal.md)
- [Dashboard](./docs/frontend/overview.md)

## Development

### Backend (`backend/`, Rust)

```bash
cd backend
cargo test --workspace
cargo test --workspace -- --ignored   # needs Docker; creates gc-test-* resources
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
ADMIN_TOKEN=dev-token-0123456789 WORK_DIR=/tmp/gc-work cargo run -p git-compose-server
```

### Frontend (`frontend/`, Vue 3 and TypeScript)

```bash
cd frontend
npm ci
npm run dev            # proxies /api to localhost:8000
npm run lint
npm run test:unit -- --run
npm run test:e2e       # the API is stubbed
npm run api:types      # after changing the API
```

## Releases

Images are published to the GitHub container registry:

```bash
docker pull ghcr.io/joconh/gitcompose:1.5.0   # a version, or :latest
```

A release is started by hand. A maintainer raises `version` under
`[workspace.package]` in `backend/Cargo.toml`, merges it, then runs the **Release**
workflow from the Actions tab with that version. It runs the tests, pushes the
image for amd64 and arm64 as `<version>` with an SBOM and build provenance,
signs it, tags the commit `v<version>`, creates a GitHub release and only then
points `latest` at it. Tick `dry_run` to build the image without publishing anything.
To check a signature:

```bash
cosign verify ghcr.io/joconh/gitcompose:1.5.0 \
  --certificate-identity-regexp '^https://github.com/joconh/GitCompose/' \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com
```

The dashboard and `GET /api/v1/status` show the running version.

## Contributing

See [CONTRIBUTING.md](./CONTRIBUTING.md).

## License

[MIT](./LICENSE)
