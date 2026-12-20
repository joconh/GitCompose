# Keeping images up to date

GitCompose deploys what Git says, so the way to update an image is to change
the tag in Git. Let a bot do it: it opens a pull request, you merge it, and the
agent deploys it at its next check (or at once with the
[push webhook](./quickstart.md#push-webhook)). Nothing changes on the server
until you merge.

The dashboard's **Update available** badge covers the other case: a tag you did
not change (`nginx:1.27`) now points at another image. It only tells you; see
[What the dashboard flags](./adding-service.md#what-the-dashboard-flags).

## Pin versions

A bot can only propose a change if there is a version to change. Use a
specific tag (`postgres:16.4`, `nginx:1.27.2`), not `latest`. A tag with a
digest (`nginx:1.27.2@sha256:...`) is also fine, and the bots below keep the
digest current. The agent does not check digest-pinned images for the badge,
because the pull request already is the notice.

For PostgreSQL, a bot will propose a new **major** version like any other
update. Do not merge it as is: a major upgrade needs the
[migration](./database-migrations.md). Tell the bot to leave majors alone (see
the rules below).

## Renovate

Renovate finds `docker-compose.yml` files on its own. Add a `renovate.json` to
the repository:

```json
{
  "$schema": "https://docs.renovatebot.com/renovate-schema.json",
  "extends": ["config:recommended"],
  "packageRules": [
    {
      "description": "Postgres majors need the migration, not a plain bump",
      "matchPackageNames": ["postgres"],
      "matchUpdateTypes": ["major"],
      "enabled": false
    }
  ]
}
```

Add `"pinDigests": true` to a rule if you want tags rewritten with their
digest. Run Renovate through the hosted app or your own instance; GitCompose
does not need to know.

## Dependabot

On GitHub, add `.github/dependabot.yml`:

```yaml
version: 2
updates:
  - package-ecosystem: "docker-compose"
    directories:
      - "/*"          # every service directory
    schedule:
      interval: "weekly"
    ignore:
      - dependency-name: "postgres"
        update-types: ["version-update:semver-major"]
```

`directories` takes the place of `directory` and accepts globs, so each service
directory with a `docker-compose.yml` is covered. If your services sit in a
subdirectory, use `"/services/*"`. Dependabot also reads `Dockerfile`s: add a
second block with `package-ecosystem: "docker"` if you build images in the
repository.

## Diun

[Diun](https://crazymax.dev/diun/) watches images and **notifies** you; it
changes nothing. Use it if you want a message and then decide yourself, or for
images you do not keep in Git. Run it next to the agent:

```yaml
services:
  diun:
    image: crazymax/diun:latest
    command: serve
    volumes:
      - ./data:/data
      - /var/run/docker.sock:/var/run/docker.sock:ro
    environment:
      TZ: Europe/Madrid
      DIUN_WATCH_SCHEDULE: "0 */6 * * *"
      DIUN_PROVIDERS_DOCKER: "true"
      DIUN_PROVIDERS_DOCKER_WATCHBYDEFAULT: "true"
      DIUN_NOTIF_NTFY_ENDPOINT: "https://ntfy.sh"
      DIUN_NOTIF_NTFY_TOPIC: "my-topic"
```

Pin the Diun image to a version, as above. Diun supports many notifiers
(Slack, Discord, Telegram, mail, webhook); see its documentation.

## Which one

| | Opens a PR | Needs Git hosting | Notifies |
|---|---|---|---|
| Renovate | yes | any (GitHub, GitLab, Gitea...) | through the PR |
| Dependabot | yes | GitHub | through the PR |
| Diun | no | no | yes |

Renovate or Dependabot fit GitCompose best: the update is a commit, so it is
reviewed, shows in **History**, and can be rolled back. Diun is a good extra
for a tag that moves without a commit.

GitCompose's own [notifications](./notifications.md) report deploys, not new
image versions; they are not a replacement for these tools.
