# contentera-omni

Omnichannel publishing engine of Contentera ([ADR-014](https://github.com/AIBits-team/contentera-plan/blob/main/adr/014-omni-publishing.md), usage in
[docs/omni.md](https://github.com/AIBits-team/contentera-plan/blob/main/omni.md), manual run with real accounts in [docs/omni-runbook.md](https://github.com/AIBits-team/contentera-plan/blob/main/omni-runbook.md)).

- `Omni` (`service.rs`): channels, posts, approvals, deliveries; every change writes the activity log in the same transaction.
- `worker.rs`: claim (`FOR UPDATE SKIP LOCKED`), publish, record, retry/back-off, lease recovery, `LISTEN/NOTIFY` wake-up.
- `adapters/`: `Channel` implementations for Telegram, Facebook Page (Graph API) and Mastodon.
- `vault.rs`: ChaCha20-Poly1305 envelope for credentials, key from `CONTENTERA_OMNI_SECRET_KEY`, rotation.
- `migrations/`: tables `contentera_omni_*`, applied by `contentera_omni::migrate` (idempotent, advisory lock).
- `testing/` (feature `test-support`): axum mocks of the three platforms with fault injection. Try them by hand with
  `cargo run -p contentera-omni --features test-support --example mock_platforms`.

The crate does not depend on `contentera-server`. Tests need PostgreSQL (`TEST_DATABASE_URL`): `cargo test -p contentera-omni`.
