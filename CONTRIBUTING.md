# Contributing

Thanks for helping. Please open an issue before a large change, so we can agree on
the direction (see [ROADMAP.md](./ROADMAP.md)).

## Build and test

```bash
cd backend
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test --workspace -- --ignored   # needs Docker; creates gc-test-* resources

cd ../frontend
npm ci
npm run lint
npm run test:unit -- --run
npm run test:e2e                      # the API is stubbed
npm run api:types                     # after changing the API; commit schema.d.ts
```

## Pull requests

- One change per pull request, with tests for new behaviour.
- CI must pass: `backend`, `backend-docker`, `frontend` and `image`.
- Keep to the layering in [Code architecture](./docs/architecture/hexagonal.md):
  the domain imports nothing, use cases depend on ports, adapters implement them.
- Never put a secret in a log line, an error message or a test fixture.

## Releases

Maintainers only: see "Releases" in the [README](./README.md).
