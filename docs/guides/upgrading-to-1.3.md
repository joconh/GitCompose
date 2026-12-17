# Upgrading to 1.3

## Labels are renamed

Every label the agent reads now starts with `gitcompose.`. The old `gitops.*`
names are **no longer read**, with no warning.

| Before | Now |
| --- | --- |
| `gitops.migration.enabled` | `gitcompose.migration.enabled` |
| `gitops.migration.driver` | `gitcompose.migration.driver` |
| `gitops.migration.strategy` | `gitcompose.migration.strategy` |
| `gitops.migration.user` | `gitcompose.migration.user` |
| `gitops.migration.volume_path` | `gitcompose.migration.volume_path` |
| `gitops.depends_on` | `gitcompose.depends_on` |

Before you update the agent, in your services repository:

```sh
grep -rl 'gitops\.' --include=docker-compose.yml . | xargs sed -i 's/gitops\.\(migration\|depends_on\)/gitcompose.\1/g'
git commit -am "Rename the git-compose labels" && git push
```

Then update the agent. A service that still has the old labels is deployed
normally but its major-version upgrade is not migrated, so check any database
before you raise its image version.
