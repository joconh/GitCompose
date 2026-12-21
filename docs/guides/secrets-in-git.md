# Secrets in Git with SOPS and age

Besides Bitwarden placeholders, the agent can read values that are kept
**encrypted in the repository** with [SOPS](https://github.com/getsops/sops).
Nothing needs a vault: the encrypted file is committed next to the compose file
and the agent decrypts it at deploy time with a key only it has.

## How it works

- A file named `*.sops.env` in a service directory (for example
  `web/db.sops.env`) is a dotenv file encrypted with SOPS.
- Its values are passed to `docker compose` as environment variables, never
  written to disk, and never part of the compose file. Use them in the compose
  file as `${NAME}`:

  ```yaml
  services:
    app:
      image: myapp:1
      environment:
        DB_PASSWORD: ${DB_PASSWORD}
  ```

- Several files are allowed. The same name in two files, a name that is not a
  valid variable name, or a name starting with `GIT_COMPOSE_SECRET_` is an
  error. Bitwarden placeholders in the same compose file keep working.
- The values are scrubbed from deploy output, the history and notifications,
  like vault secrets. Changing the file is a change in Git, so the service is
  redeployed.
- Only files directly in the service directory are read, and links are ignored.
  A file that cannot be decrypted stops the deploy with the reason from `sops`.

## Setting it up

1. Make an age key and keep it safe:

   ```bash
   age-keygen -o age.key        # prints the public key: age1...
   ```

2. Encrypt a dotenv file with the public key and commit it:

   ```bash
   sops encrypt --age age1... --input-type dotenv --output-type dotenv \
     plain.env > web/db.sops.env
   ```

   To edit it later: `SOPS_AGE_KEY_FILE=age.key sops web/db.sops.env`.
   A `.sops.yaml` in the repository saves repeating `--age`.

3. Give the agent the **private** key, by value or as a file:

   ```yaml
   environment:
     SOPS_AGE_KEY_FILE: /run/secrets/age.key   # or SOPS_AGE_KEY: AGE-SECRET-KEY-1...
   ```

The image includes `sops`. Only `PATH`, `HOME`, `SOPS_AGE_KEY`,
`SOPS_AGE_KEY_FILE` and `XDG_CONFIG_HOME` are visible to it.

## Checking the files in the dashboard

The service's **Secrets** tab lists each `*.sops.env` file below the vault
placeholders. It decrypts every file to show whether the agent's key works (or
the error `sops` gives), and lists the variable names, never the values. A
variable the compose file does not read as `$NAME` or `${NAME}` is marked
**Not used**, which catches leftovers and misspelled names.

## Limits

- Dotenv files only (`*.sops.env`); YAML or JSON files are not read.
- age keys (and whatever `sops` finds with those variables); KMS and PGP keys
  need their own credentials, which are not passed on.
- Anyone who can read the agent's environment or key file can decrypt
  everything in the repository: protect it as you would the vault credentials.
