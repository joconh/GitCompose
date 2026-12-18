# Security

## Reporting a vulnerability

Please report it privately through GitHub: open the **Security** tab of this
repository and choose **Report a vulnerability**. Do not open a public issue for
it. You will get an answer as soon as the maintainer can read it; this is a
volunteer project, so there is no guaranteed response time.

## What the agent has access to

- The **Docker socket**, which is full control of the host.
- Your **vault credentials** (`BW_*`) and, once resolved, the secrets of your services.
- A **Git deploy key**, if you set one.

A flaw that exposes the dashboard or API without a session, leaks a secret, or
lets a request run something on the host is in scope.

## Running it safely

- Serve the dashboard over HTTPS and set `COOKIE_SECURE=true`.
- Use a long random `ADMIN_TOKEN` (`openssl rand -hex 32`); the agent refuses one shorter than 16 characters.
- Set `SSH_KNOWN_HOSTS`; without it Git host keys are not verified.
- Do not expose the dashboard to the internet without a reverse proxy
  (see [the guide](./docs/guides/reverse-proxy.md)).
- Custom actions run the commands of `actions.yml` in the agent container, which
  has the Docker socket. Anyone who can push to the repository or sign in can
  run them: review changes to `actions.yml` as you would code.
- Injected secrets are visible to anyone who can run `docker inspect`.

Only the latest release is supported.
