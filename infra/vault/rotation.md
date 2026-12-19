# Rotate the local vault root key

Run this offline from a trusted maintenance host. Rotation authenticates every secret version, including disabled entries, historical versions and Omni channel credentials. It rewraps their data keys and replaces the startup marker. Secret ciphertext, application revisions, channel references and upstream credentials stay unchanged. If a credential may have leaked, revoke it with its provider separately.

## Upgrade an existing SM1 installation

**Before starting an upgraded vault-enabled server**, stop all CMS nodes, workers and writers. Take coordinated database backups and preserve the matching key separately. Rehearse recovery on an isolated copy. As the vault database owner, run the following once against the existing vault. The example uses a configured PostgreSQL service.

```sh
psql -X -v ON_ERROR_STOP=1 --single-transaction -d service=vault_owner -f infra/vault/key-versions.sql
```

Fresh installations already include this migration. Existing records start at generation 1. Use matching server and CLI builds from the same revision. Initialize a fresh vault by starting the server once before attempting rotation.

## Prepare a maintenance window

1. Pause writers and stop all replicas. Back up the CMS and vault with a record of the deployment ID and root generation. Keep the old key available for backup recovery.
2. Provision a separate, short-lived PostgreSQL login with CONNECT on the vault database. As owner, grant only the maintenance privileges below. Protect its connection URL in an absolute, owner-only regular file outside the repository. Use verified TLS for remote PostgreSQL. Keep these privileges off the normal server login.
3. Stage a new 32-byte binary key and independently back it up **before** applying. Both key files must remain available until restart and recovery are verified. Never overwrite the current key in place.

```sh
psql -X -v ON_ERROR_STOP=1 -d service=vault_owner -v rotator=vault_rotator -f infra/vault/grant-rotation.sql
psql -X -d service=vault_owner -c 'SELECT deployment, key_version FROM vault.settings'
cargo build --locked -p contentera-cli -p contentera-server
export CONTENTERA_VAULT_ROTATION_URL_FILE="$HOME/.config/contentera/rotation.url"
export CONTENTERA_VAULT_KEY_FILE="$HOME/.config/contentera/vault.key"
export CONTENTERA_VAULT_NEXT_KEY_FILE="$HOME/.config/contentera/vault-v2.key"
(umask 077 && set -C && openssl rand 32 > "$CONTENTERA_VAULT_NEXT_KEY_FILE")
```

## Verify and apply

The example assumes generation 1. Replace the expected number and paths on later rotations. Confirm the target database, generation and count before applying. Install both binaries side by side. The CLI invokes the server maintenance mode locally without a network listener or admin session.

```sh
./target/debug/contentera secrets rotate-root --dry-run --from-version 1
```

Dry run authenticates the marker and all stored values and tests rewrapping under the new key. It takes the same lock as apply and commits no changes. A competing writer or rotation can cause a lock failure. After a successful rehearsal, run the following separately.

```sh
./target/debug/contentera secrets rotate-root --apply --from-version 1
```

Apply repeats verification inside a single PostgreSQL transaction. Plan for the transaction log and lock duration of a full vault rewrite. A deferred foreign key prevents committed mixtures of generations. A running node holding the previous generation cannot continue writing after rotation.

## Restart or recover

If the command was interrupted or the client lost its connection, wait for the database session to finish. Check the authoritative state before retrying.

```sql
SELECT deployment, key_version FROM vault.settings;
SELECT key_version, count(*) FROM vault.versions GROUP BY key_version;
SELECT at, db_actor, revision AS new_generation, versions_processed
FROM vault.events WHERE action = 'root.rotate' ORDER BY at DESC LIMIT 5;
```

- **Original generation** — the transaction did not commit. Keep the original key active. Resolve the failure and repeat the dry run.
- **New generation and matching audit entry** — switch every server's `CONTENTERA_VAULT_KEY_FILE` to the staged file. Start one node, verify login, a test write and Omni credential access, then resume other replicas. The CLI does not edit deployment settings.
- **Unexpected generation or inconsistent records** — leave writers stopped and investigate. Never create a replacement key to recover lost data.

Disable the maintenance login and remove its credentials from the host after verification. Keep previous keys protected for the retention period of backups that require them. Restore a pre-rotation backup with its original key and matching CMS snapshot. Apply the schema upgrade if the backup predates it. Do not mix snapshots across generations.

## Regression check

Set `SM_TEST_ROTATION_URL` to a disposable empty PostgreSQL database with schema creation privileges. Run `cargo test --locked -p contentera-server --bin contentera-server rotation -- --include-ignored`. The test creates an isolated fixture in a rolled-back transaction and exercises 129 versions and a simulated audit failure.
