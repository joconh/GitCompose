# Custom Actions for Services

The Custom Actions feature allows you to define service-specific operational tasks that can be triggered directly from the `git-compose` dashboard with the click of a button. This turns the UI into a powerful, centralized control panel for common maintenance or administrative tasks without needing to access the server console.

## How It Works

1.  **Definition**: You define actions by creating a manifest file named `actions.yml` within your service's directory in the Git repository.
2.  **Discovery**: The agent reads the `actions.yml` of a service when its page is opened. There is nothing to deploy: the file is read from the work tree after a sync.
3.  **Execution**: When you click an action button in the dashboard, the agent runs the command with `sh -c`. Every run is recorded with its outcome and output.

## Creating `actions.yml`

1.  In your service's directory in your Git repo, create a file named `actions.yml`.
2.  Define your actions using the following YAML structure:

```yaml
# Example: postgres/actions.yml
actions:
  # A simple action
  - name: "Optimize (Vacuum)"
    icon: "bolt" # A Heroicons name (`zap` also works)
    command: "docker exec postgres psql -c 'VACUUM ANALYZE'"
    description: "Reclaims space and refreshes the planner statistics of every table"

  # An action requiring confirmation
  - name: "Restart Database"
    icon: "arrow-path" # `refresh` also works
    color: "orange" # Can be blue, green, red, yellow, indigo, purple, pink, gray
    command: "docker restart postgres"
    confirm: true # Shows a confirmation dialog before executing
    description: "Restarts the database container"

  # An action running a script from the host
  - name: "Manual DB Backup"
    icon: "circle-stack" # `database` also works
    color: "blue"
    command: "sh ./scripts/backup_db.sh" # Assumes script is in /data/postgres/scripts/
    description: "Takes a database backup right now"
    # Note: the working directory is the service directory in the agent's work tree
```

### Action Properties

*   `name` (String, Required): The display name of the button in the UI.
*   `icon` (String, Optional): The name of a [Heroicon](https://heroicons.com) (outline) to show on the button, e.g. `play`, `trash`, `arrow-path`. `zap`, `refresh`, `database` and `cog` are accepted for `bolt`, `arrow-path`, `circle-stack` and `cog-6-tooth`. If omitted or unknown, `play` is used.
*   `color` (String, Optional): The color theme for the button. Options: `blue` (default), `green`, `red`, `yellow`, `orange`, `indigo`, `purple`, `pink`, `gray`.
*   `command` (String, Required): The shell command, run with `sh -c` **inside the agent container**, in the service directory, with no input. The agent has the Docker socket, so `docker exec` and `docker restart` work. It is stopped after 10 minutes. Its output is shown in the dashboard and kept (the last 16 KiB of each run, the last 50 runs of a service).
*   `confirm` (Boolean, Optional): If `true`, a confirmation dialog will appear in the UI before the command is sent to the agent. Defaults to `false`.
*   `description` (String, Optional): A short tooltip or explanatory text shown on hover or alongside the button.

## Using Custom Actions

1.  **Create `actions.yml`**: Place the `actions.yml` file in your service's directory in your Git repository (e.g., next to `docker-compose.yml`).
2.  **Commit and Push**: Add, commit, and push the `actions.yml` file.
    ```bash
    git add my-service/actions.yml
    git commit -m "Add custom actions for my-service"
    git push
    ```
3.  **Agent Sync**: The agent pulls the change in its next sync cycle. An `actions.yml` alone does not trigger a deploy.
4.  **Dashboard**: Navigate to the service's detail page in the `git-compose` dashboard.
5.  **New Tab**: A new "Actions" tab will appear.
6.  **Execute**: Click the desired action button. If `confirm` is true, confirm the action in the dialog. The output and the outcome appear below the buttons, and under *Recent runs*. A command that exits with a non-zero status is shown as `failed`.

The browser sends only the name of the action. The command is read from the file at the moment of the run. An invalid `actions.yml` (a missing name or command, an unknown color, a repeated name) hides the tab; the Files tab still shows the file.

## Security Considerations

*   **Powerful Commands**: Custom actions can execute arbitrary commands on the host or inside containers. Ensure the commands defined are safe and necessary.
*   **Access Control**: Anyone who can sign in to the dashboard can trigger these actions. There are no roles.
*   **Command Source**: Commands are defined in the Git repository, making them auditable. However, changes take effect after a sync.

Custom Actions provide a flexible and user-friendly way to extend the operational capabilities of the `git-compose` dashboard for your specific services.