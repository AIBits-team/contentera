# Secret Manager preview

This feature is opt-in. Use a disposable installation for evaluation. The packaged Admin UI and Rust CLI can manage encrypted values and view metadata. Only trusted application code can use plaintext. Omni is the first application consumer. Arbitrary operator-created secrets have no automatic application bindings. Nothing here injects values into environment variables, templates, AI tools or plugins.

**Existing vaults** require the [one-time generation migration](rotation.md#upgrade-an-existing-sm1-installation) before starting this build.

## Provision a separate database

Run a full node with a stable JWT signing secret, secure mode and a packaged admin built with `VITE_CONTENTERA_URL=/api`. Use the node's loopback admin listener or a restricted management network with TLS. Do not expose this listener on the public content origin. The default development Compose configuration needs additional setup and will reject vault startup in insecure mode.

1. Provision an isolated PostgreSQL database with a dedicated non-owner login such as `vault_runtime`. Give that login CONNECT. Keep the ordinary CMS login out of the vault database and keep both runtime logins separate from the migration owner. Do not use superuser logins. Restrict network access to the trusted server and database operators.
2. Using the owner connection, apply the schema once. This example uses a previously configured PostgreSQL service.

   ```sh
   psql -X -v ON_ERROR_STOP=1 -v runtime=vault_runtime -d service=vault_owner -f infra/vault/install.sql
   ```

3. For a **new deployment only**, generate a 32-byte binary key outside the checkout. Store it separately from database backups. Provide an absolute path to a second file containing the vault runtime PostgreSQL URL. Use private regular files owned by the service user (0600 or 0400 on Unix). Do not use symlinks. No credential values belong in the checkout.

   ```sh
   export CONTENTERA_VAULT_KEY_FILE="$HOME/.config/contentera/vault.key"
   export CONTENTERA_VAULT_DATABASE_URL_FILE="$HOME/.config/contentera/vault.url"
   (umask 077 && mkdir -p "$HOME/.config/contentera" && set -C && openssl rand 32 > "$CONTENTERA_VAULT_KEY_FILE")
   ```

4. Start the server. The initial start binds a new empty vault to that key. An existing vault with a missing or incorrect key cannot be opened. Never regenerate the key when restarting. Configure each replica with the same key, vault database and CMS identity database.
5. Grant a current human administrator access to a namespace. As vault owner, replace the example UUID with the real CMS user ID. Leave `can_write` false for metadata-only access. Remove the row to revoke the grant.

   ```sql
   INSERT INTO vault.grants(actor, namespace, can_write, expires_at)
   VALUES ('00000000-0000-0000-0000-000000000001', 'integrations', true, now() + interval '1 hour');
   ```

## Use the vault

Sign in with a password and open **Developer → Secrets** within five minutes. Refresh tokens, static API tokens and agent tokens cannot initiate vault operations. A freshly issued access token remains a bearer credential until expiry or the five-minute limit. Remove the grant for immediate revocation on subsequent requests. Keep management requests out of proxy body logs and session recording.

Use a path like `integrations/mail`. Each segment starts with a lower-case ASCII letter and accepts lower-case letters, digits, hyphens and underscores up to 48 characters. The system namespace is reserved. New values are UTF-8 strings up to 16 KiB. Disable retires the active value. Restore decrypts an older version inside the service and writes a new version. Confirm that the upstream credential is still valid before restoring it.

The CLI uses the loopback admin port (default 8081, override with `CONTENTERA_ADMIN_PORT`). Point `CONTENTERA_SESSION_FILE` to a private 0600 file containing only the access JWT from a fresh password login. Do not use a refresh token. Remove the session file when finished. Send values on stdin, including any intended trailing newline.

```sh
contentera secrets list
contentera secrets set integrations/mail --if-version 0 < /private/input
contentera secrets history integrations/mail
contentera secrets set integrations/mail --if-version 1 < /private/replacement
contentera secrets disable integrations/mail --if-version 2
contentera secrets restore integrations/mail 1 --if-version 3
```

A stale revision returns 409. Refresh the list before deciding whether to retry. The private management handler accepts authenticated requests on the packaged admin listener only. It verifies identity and grants, not the calling executable. No client operation returns plaintext. Successful changes and their audit records commit together. Inspect `vault.events` through a separately restricted auditor account. Keep an independent protected audit copy for production use.

## Optional Omni cutover

**This changes existing channel records.** Stop all writers and workers first. Take coordinated backups of the CMS and vault databases, the vault key and existing Omni keys. Test recovery on an isolated copy. Do not run mixed versions.

- For the first boot set `CONTENTERA_VAULT_OMNI=1`, retain the existing `CONTENTERA_OMNI_SECRET_KEY` and any previous keys needed for legacy channels. Disable the worker during migration with `CONTENTERA_OMNI_WORKER=false`.
- The server imports the primary key under the protected system namespace. For each legacy channel it decrypts the old envelope, stores a separate encrypted version, verifies the value and conditionally replaces the channel credential with an immutable reference. A failed migration can leave completed references and unreferenced vault versions. Fix the cause and restart with the same keys. Do not remove the vault or change the keys mid-migration.
- Verify all channels, then restart with the vault flag and without the legacy Omni key variables. Confirm successful startup and channel validation before enabling publishing. Keep retired keys offline for prior backups. An unexpected key conflict stops startup.
- Back up both databases together with writers paused. To roll back, restore the matching pre-migration snapshots and keys before starting older software. Reconcile later writes and external deliveries before resuming. Restoring only one database can break references.

## Verification

Run `cargo test -p contentera-server --bin contentera-server` for envelope tests. The database tests write fixtures. Use dedicated test databases and the two vault file variables above. Set `SM_TEST_DATABASE_URL` to an empty test CMS database and `SM_TEST_VAULT_OWNER_URL` to the test vault owner connection. Run the same test command with `-- --include-ignored`.

For a disposable running server, grant the test administrator write access to the `test` namespace. Set the test-only admin email, password and port in `CONTENTERA_ADMIN_EMAIL`, `CONTENTERA_ADMIN_PASSWORD` and `CONTENTERA_ADMIN_PORT`. Run `node admin/e2e/secrets.mjs` with Chrome and the admin dependencies installed.

## Limits

Use the [offline rotation workflow](rotation.md) to rewrap data keys before switching root keys. Changing the file without rewrapping will make the vault unavailable. Managed key providers, scoped approval for human reveal, automatic orphan cleanup and audit forwarding are outside this preview. A compromised vault process or an operator controlling both the key and database can access secrets.
