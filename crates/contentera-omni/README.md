# contentera-omni

Omnichannel publishing engine of Contentera ([ADR-014](https://github.com/AIBits-team/contentera-plan/blob/main/adr/014-omni-publishing.md), usage in
[docs/omni.md](https://github.com/AIBits-team/contentera-plan/blob/main/omni.md), manual run with real accounts in [docs/omni-runbook.md](https://github.com/AIBits-team/contentera-plan/blob/main/omni-runbook.md)).

- `Omni` (`service.rs`): channels, posts, approvals, deliveries; every change writes the activity log in the same transaction.
- `worker.rs`: claim (`FOR UPDATE SKIP LOCKED`), publish, record, retry/back-off, lease recovery, `LISTEN/NOTIFY` wake-up.
- `adapters/`: `Channel` implementations for Telegram, Facebook Page, Mastodon, LinkedIn, Zalo OA, X, YouTube, TikTok and custom HTTP.
- `vault.rs`: ChaCha20-Poly1305 envelope for credentials, key from `CONTENTERA_OMNI_SECRET_KEY`, rotation.
- `migrations/`: tables `contentera_omni_*`, applied by `contentera_omni::migrate` (idempotent, advisory lock).
- `testing/` (feature `test-support`): axum platform mocks with fault injection. Try them by hand with
  `cargo run -p contentera-omni --features test-support --example mock_platforms`.

The crate does not depend on `contentera-server`. Tests need PostgreSQL (`TEST_DATABASE_URL`): `cargo test -p contentera-omni`.

## Custom HTTP publishing

Channel readers can call `GET /omni/integrations` to discover integration kinds and default
limits. To enable `custom_http`, set `CONTENTERA_OMNI_CUSTOM_ENDPOINTS` on every API and worker
node to a comma-separated list of exact HTTPS URLs, for example `https://publisher.example/posts`.
Use dedicated publishing endpoints without credentials, query strings or fragments.
Only approve services you trust to receive post content and authentication headers.
The connector checks resolved addresses, disables redirects and skips system proxies.
Use outbound network restrictions as an additional safeguard.

In Admin, open **Publishing → Integrations** to configure a custom HTTP channel.
Use dotted destination fields such as `article.title` for nested objects. Preview uses
sample content. Set the external ID path and optionally the URL path to match the receipt.
**Test connection** sends the draft below to `POST /omni/integrations/test` with channel
creation permission. Only a HEAD request reaches the receiver, including the configured
authentication. This saves nothing and does not verify POST handling or receipt mapping.
**Save channel** repeats the connection check and stores the channel. Readers can inspect
mappings, and users with update permission can recheck a saved connection.

### Reuse a mapping in Admin

On a saved custom channel, select **Export template**. Version 1 JSON contains the
authentication method, destination field names, source selections and receipt paths.
Review these names and paths before sharing. The file excludes the endpoint, channel
name, credential reference, token and fixed text values. API configurations that the
visual builder cannot represent, such as literal arrays, cannot be exported.

Select **Import template** to open a local draft. Supply a name, approved endpoint,
any fixed text and fresh credentials. Verify the mappings before testing or saving.
Importing alone makes no request to the receiver and leaves saved channels unchanged.
Templates support up to 512 fields and 256 KiB per file. The 64 KiB payload limit still applies.

### Create a channel through the API

Send this JSON to `POST /omni/channels` with channel management permission.
Replace the token placeholder with the actual credential. Only the separate
`credentials` object is encrypted. All configuration and literal payload values are readable by channel readers.

```json
{
  "kind": "custom_http",
  "name": "Company website",
  "config": {
    "endpoint": "https://publisher.example/posts",
    "method": "POST",
    "authentication": {"type": "bearer", "credential": "company_key"},
    "payload": {
      "title": "{{post.title}}",
      "content": "{{post.body}}",
      "link": "{{post.link}}",
      "attachments": "{{post.media}}",
      "reference": "{{delivery.idempotency_key}}"
    },
    "response": {"external_id": "$.data.id", "url": "$.data.url"}
  },
  "credentials": {"company_key": "REPLACE_WITH_TOKEN"}
}
```

The receiver must accept an authenticated `HEAD` on the same endpoint with a 2xx response
for setup and validation. Validation never sends a sample post. For a receiver without
authentication use `{"type":"none"}` and empty credentials. Keep permissions to manage
channels limited to trusted users. Rotate credentials on the channel. Create a new channel
to change the destination or mapping so pending approvals retain their original meaning.

After approval the worker sends a JSON POST with a stable `Idempotency-Key` header.
Use the five placeholders above as entire JSON values. Objects, arrays and constants
can be nested up to 16 levels. Missing title and link become null. Media stays an array.
The template limit is 64 KiB and the outgoing JSON limit is 1 MiB.

Return 2xx with JSON up to 64 KiB, for example
`{"data":{"id":42,"url":"https://publisher.example/posts/42"}}`.
Paths start with `$.` and use dot-separated keys or zero-based indexes such as
`$.items.0.id`. An ID must be a nonempty string or integer. The public HTTPS URL is optional.
An unconfirmed response, including missing ID, goes through Omni's unknown-outcome
handling. Check the receiver before explicitly allowing any duplicate retry.
Rate limits honor numeric `Retry-After` seconds. Custom channels have no unpublish or lookup operation.
