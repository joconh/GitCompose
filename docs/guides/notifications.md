# Notifications

The agent reports deploys that failed, services that were healed, pruned or
migrated, and similar events. Telegram is one channel
(`TELEGRAM_BOT_TOKEN` and `TELEGRAM_CHAT_ID`). A second one is a URL that
receives a `POST` for each message:

```
NOTIFY_URL=https://hooks.slack.com/services/T000/B000/XXXX
NOTIFY_FORMAT=slack
```

Both channels can be on at once. Delivery is best effort: a receiver that is
down or refuses a message is logged (without the URL, which often holds a
token) and never fails a deploy. Each request waits at most 5 seconds.

| `NOTIFY_FORMAT` | Receiver | What is sent |
|---|---|---|
| `json` (default) | Your own | `{"event": "success" or "failure", "message": "...", "text": "..."}` |
| `slack` | Slack incoming webhook | `{"text": "..."}`, with `&`, `<` and `>` escaped |
| `discord` | Discord webhook | `{"content": "...", "allowed_mentions": {"parse": []}}`, so `@everyone` in a message pings nobody |
| `ntfy` | [ntfy](https://ntfy.sh) topic URL | The message as the body; `Title`, `Priority` (`high` for failures) and `Tags` as headers |
| `gotify` | Gotify `https://host/message?token=APP_TOKEN` | `{"title", "message", "priority"}` |

Messages are cut at 1900 characters. `NOTIFY_URL` must start with `http://` or
`https://`; the agent refuses to start with an unknown `NOTIFY_FORMAT`.

Treat `NOTIFY_URL` as a secret: anyone who has it can post to your channel.
