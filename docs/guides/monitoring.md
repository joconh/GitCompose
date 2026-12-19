# Monitoring with Prometheus

Set `METRICS_TOKEN` (at least 16 characters, for example `openssl rand -hex 32`)
and restart. `GET /api/v1/metrics` then answers in the Prometheus text format to
requests that carry that token. Without the variable the endpoint does not exist.

```yaml
scrape_configs:
  - job_name: git-compose
    metrics_path: /api/v1/metrics
    authorization:
      credentials: <METRICS_TOKEN>
    static_configs:
      - targets: ["git-compose.example.com"]
    scheme: https
```

| Metric | Meaning |
|---|---|
| `gitcompose_info{version}` | The running version |
| `gitcompose_last_sync_ok` | 1 if the last sync succeeded |
| `gitcompose_last_sync_timestamp_seconds` | When the last sync finished; 0 before the first |
| `gitcompose_services{state}` | Services by sync state: `synced`, `out_of_sync`, `failed`, `progressing`, `unknown` |
| `gitcompose_service_sync_state{service,state}` | 1 for the state a service is in |
| `gitcompose_service_paused{service}` | 1 if a rollback paused automatic sync |
| `gitcompose_service_last_deploy_timestamp_seconds{service}` | When the latest deploy finished |
| `gitcompose_service_last_deploy_success{service}` | 1 if the latest deploy succeeded |
| `gitcompose_service_recent_deploys{service,outcome}` | Deploys in the history (the last 50) by outcome; a gauge, not a counter |
| `gitcompose_services_error` | 1 if the services could not be read, so the per-service metrics are missing |

Useful alerts:

```yaml
- alert: GitComposeSyncStale
  expr: time() - gitcompose_last_sync_timestamp_seconds > 3600
- alert: GitComposeServiceOutOfSync
  expr: gitcompose_service_sync_state{state=~"out_of_sync|failed"} == 1
  for: 15m
```

Scraping reads the sync state of every service, which asks Docker and Compose,
so do not scrape more often than every 30 seconds.
