# Checking the vault connection

Use this after changing the Bitwarden CLI, your vault server or its certificate.
It runs the same steps as a deploy against your real vault, from your own
computer, and prints no secrets.

## What you need

- The `bw` binary you want to check: either the one in the image
  (`docker run --rm --entrypoint cat <image> /usr/local/bin/bw > bw`, which only
  runs on Linux) or a download for your system from the
  [Bitwarden releases](https://github.com/bitwarden/clients/releases) (`bw-oss-*`
  for the build the image uses).
- A Rust toolchain.
- The name of a login item that has a password.

## Run it

```bash
export BITWARDENCLI_APPDATA_DIR="$(mktemp -d)"   # keeps your own bw login untouched
export GC_BW_PROGRAM=/path/to/bw
export GC_BW_SERVER=https://vault.example.com
export GC_BW_CLIENTID=user.xxxxxxxx
export GC_BW_CLIENTSECRET=...
export GC_BW_PASSWORD=...        # your master password
export GC_BW_ITEM=name-of-an-item
# export GC_BW_INSECURE_TLS=true   # or GC_BW_CA_FILE=/path/to/ca.pem, for a self-signed vault

cd backend
cargo test -p git-compose-adapters --test bitwarden_live -- --ignored --nocapture
```

Use a throwaway shell, or `unset` the variables afterwards: they include your
master password.

## What passing means

- login, unlock and sync work;
- an existing item is found and has a password (only its length is printed);
- a missing item is reported as missing, not as an error;
- the agent recovers when another `bw` login replaces its session.

If it fails, the message names the step. Keep the previous image tag so you can
go back.
