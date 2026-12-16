# Reverse proxy

A proxy in front of the dashboard must:

- **Pass WebSocket upgrades.** Without them, logs and CPU/memory stay empty while
  the rest works.
- **Forward the original `Host` header.** Requests whose `Origin` differs from
  `Host` are refused with `403`.
- **Allow long requests.** Deploys and migrations started from the dashboard, and
  quiet log streams, outlast the usual 60 seconds.

Behind HTTPS, also set `COOKIE_SECURE=true`.

## Nginx Proxy Manager

On the proxy host, turn on **Websockets Support**, and on the **Advanced** tab add:

```nginx
proxy_read_timeout 1h;
proxy_send_timeout 1h;
```

## nginx

```nginx
# in the http block
map $http_upgrade $connection_upgrade {
    default upgrade;
    ''      close;
}

# in the server block
location / {
    proxy_pass http://127.0.0.1:8000;
    proxy_http_version 1.1;
    proxy_set_header Host $host;
    proxy_set_header Upgrade $http_upgrade;
    proxy_set_header Connection $connection_upgrade;
    proxy_read_timeout 1h;
    proxy_send_timeout 1h;
}
```

## Checking WebSockets

This needs no login. Replace the host:

```bash
curl -i --http1.1 https://your.host/api/v1/containers/x/stats \
  -H 'Origin: https://example.invalid' \
  -H 'Connection: Upgrade' -H 'Upgrade: websocket'
```

`403` means the upgrade reached the agent. `401` means the proxy removed it.
