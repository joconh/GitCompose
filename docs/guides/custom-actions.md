# Custom Actions for Services

> **Not implemented.** This describes an idea; no version of the agent reads
> `actions.yml`.

The Custom Actions feature allows you to define service-specific operational tasks that can be triggered directly from the `git-compose` dashboard with the click of a button. This turns the UI into a powerful, centralized control panel for common maintenance or administrative tasks without needing to access the server console.

## How It Works

1.  **Definition**: You define actions by creating a manifest file named `actions.yml` within your service's directory in the Git repository.
2.  **Discovery**: The `git-compose` agent scans each service directory for this `actions.yml` file.
3.  **Execution**: When you click an action button in the dashboard, the agent executes the corresponding command on the host machine or inside a specific container.

## Creating `actions.yml`

1.  In your service's directory in your Git repo, create a file named `actions.yml`.
2.  Define your actions using the following YAML structure:

```yaml
# Example: postgres/actions.yml
actions:
  # A simple action
  - name: "Optimize (Vacuum)"
    icon: "zap" # Uses Heroicons name
    command: "docker exec postgres psql -c 'VACUUM ANALYZE'"
    description: "Reclaims space and refreshes the planner statistics of every table"

  # An action requiring confirmation
  - name: "Restart Database"
    icon: "refresh"
    color: "orange" # Can be blue, green, red, yellow, indigo, purple, pink, gray
    command: "docker restart postgres"
    confirm: true # Shows a confirmation dialog before executing
    description: "Restarts the database container"

  # An action running a script from the host
  - name: "Manual DB Backup"
    icon: "database"
    color: "blue"
    command: "sh ./scripts/backup_db.sh" # Assumes script is in /data/postgres/scripts/
    description: "Takes a database backup right now"
    # Note: The working directory for host commands is the service directory (/data/service_name/)
```

### Action Properties

*   `name` (String, Required): The display name of the button in the UI.
*   `icon` (String, Optional): The name of a Heroicon to display on the button (e.g., `cog`, `play`, `trash`). If omitted, a default icon is used.
*   `color` (String, Optional): The color theme for the button. Options: `blue` (default), `green`, `red`, `yellow`, `orange`, `indigo`, `purple`, `pink`, `gray`.
*   `command` (String, Required): The shell command to execute. This can be a command to run inside a container (using `docker exec`) or a script/command to run on the host.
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
3.  **Agent Sync**: The `git-compose` agent will detect the change and read the `actions.yml` file during its next sync cycle.
4.  **Dashboard**: Navigate to the service's detail page in the `git-compose` dashboard.
5.  **New Tab**: A new "Actions" tab will appear.
6.  **Execute**: Click the desired action button. If `confirm` is true, confirm the action in the dialog. The command will be executed by the agent.

## Security Considerations

*   **Powerful Commands**: Custom actions can execute arbitrary commands on the host or inside containers. Ensure the commands defined are safe and necessary.
*   **Access Control**: Currently, anyone with access to the `git-compose` dashboard can trigger these actions. Plan accordingly.
*   **Command Source**: Commands are defined in the Git repository, making them auditable. However, changes take effect after a sync.

Custom Actions provide a flexible and user-friendly way to extend the operational capabilities of the `git-compose` dashboard for your specific services.