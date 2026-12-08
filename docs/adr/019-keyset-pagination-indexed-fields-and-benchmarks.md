# ADR-019: Keyset pagination, indexed fields with index suggestions, and a benchmark harness

- **Status:** Proposed
- **Date:** 2026-12-08
- **Deciders:** TODO

## Context

The performance stream of Phase 3 asked for numbers first ([performance.md](../performance.md)): `ochna-bench` runs a
real `ochna-server` against PostgreSQL at 10 thousand, 100 thousand and one million items. It found, on typed
collections:

1. **Deep `offset` is linear.** Page 10 000 of a million items costs 1.2 to 3.4 s of PostgreSQL time for the rows that are
   skipped (and the per-row JSON expression is evaluated for them too). Nothing in the API offered an alternative; clients
   that follow a list to its end (exports, sync jobs, an agent reading everything) are quadratic.
2. **A filter or a sort on a column without an index reads the whole table.** There was no way to ask for an index except
   `unique`, which changes meaning. Whether it matters depends on the workload, which only the running server knows.
3. **A relation key (`author_id`) has no index**, so every one-to-many expansion in GraphQL
   (`child.fk IN (...)`) is a scan of the child table.
4. **Concurrent writers of one flex item failed.** Two requests changing the same flex item at the same moment computed the
   same revision version and one of them failed on the unique constraint of `ochna_revisions` (a 500 to the client
   although both writes were valid).

## Decision

**Keyset pagination** on typed collections, in all three protocols and one place of the code (the Operation IR):

- `ReadOp` gets `after` (the order-key values of the last row of the previous page) and `cursor` (also compute the next
  page's values). The compiler writes the predicate "row comes after these values" for the whole sort, including the
  implicit `id` tie-break and PostgreSQL's NULL placement, and fetches `limit + 1` rows: the extra row says that a next
  page exists. For a first key that is `NOT NULL`, or nullable but sorted descending, the predicate also carries the
  redundant range `k >= v` (`<=` descending), which lets PostgreSQL seek in an index on `k` instead of scanning from the
  start. A nullable key sorted ascending cannot carry that range in one statement (NULL sorts after everything), so the
  compiler reads the non-NULL values (with the range) and the NULL group as two `UNION ALL` branches, each with its own
  `ORDER BY ... LIMIT`, and the outer query merges at most `2 * limit` rows. An `EXPLAIN (ANALYZE)` test on 30 000 rows
  (`crates/ochna-query/tests/keyset_plan.rs`) asserts that all four key shapes examine a bounded number of rows.
- Adapters hand clients an opaque cursor string, `base64url({"o": ["views-", "id+"], "v": [...]})`:
  the sort it belongs to plus the values. A cursor of another sort is refused with `invalid_operation`, so a client cannot
  silently page in the wrong order. Cursors are **not signed**: they contain only values of fields the caller sorted by
  (and therefore may read), and forging one can only move the start of a page inside rows the caller could filter to
  anyway; permissions never depend on them.
- REST: `after=<cursor>` and `meta=next_cursor` (`meta.next_cursor` is `null` on the last page); GraphQL: `after` argument
  and `next_cursor` on the page type; SOAP: `after` and `nextCursor` elements. Not combinable with `offset`. Flex
  collections answer `not_supported` (their order keys live in EAV rows; a follow-up).
- `total_count` is unaffected by the cursor position (it counts the filter, not the page).

**Indexed fields.** `FieldDef::indexed` (REST `"indexed": true` on create and `PATCH` of a field) creates a plain btree
index on the column. It is refused on `unique` (already indexed), `text`, `json` and on flex collections. Adding it to an
existing field is a `rewrite`-class change (needs `confirm`: building the index blocks writes), dropping it is `instant`.
Migration `0005_field_indexed.sql` adds `is_indexed` to `ochna_fields`.

**Index suggestions.** The enforcement point counts, in memory per node, how often reads filtered by or sorted by each
typed field (the caller's filter and the permission's row filter). `GET /schema/index-suggestions` (administrators) lists
fields over a usage threshold on collections over a size threshold that have no index, and every relation key
(`<collection>_id` uuid fields, which GraphQL expansion filters by), each with the exact `PATCH` that would add the index.
Nothing is applied automatically: an index costs write time and disk and blocks writes while it builds, so a person (or an
agent through a change set) decides.

**Concurrent flex revisions.** The flex write path takes `pg_advisory_xact_lock` on `collection:id` (keys sorted, so bulk
writes cannot deadlock) in the transaction that records the revision, before the version is computed.

**Count-only reads and flex overload (found by the benchmark).** A read with `limit 0` and `total_count` (the shape of the
post-write permission checks, one per check) no longer runs the row statement; it is one `count(*)`. And the flex store
treated any pool acquire timeout as "the flex database is down" and flipped the collection to `flex_unavailable`; with 64
concurrent bulk writers over a pool of 10 that made every flex request fail until the next health probe. A timeout while
the pool is at its maximum size is now overload (`503`, the client retries) and the availability flag and the probe leave
it alone; a timeout with a pool below its maximum (connections refused) is still an outage.

**Benchmark harness.** `crates/ochna-bench` (not shipped; `publish = false`) starts the server binary as a child process,
creates fresh databases, seeds, drives REST/GraphQL/SOAP over HTTP/1.1 keep-alive connections, and reports throughput,
p50/p95/p99 and CPU split per scenario; it marks runs that started while other tenants used the machine.

## Consequences

- Deep pagination is O(page) instead of O(offset) on typed collections; the numbers are in performance.md.
- The cursor format is part of the API from now on; `o` carries a signature so it can evolve (a new signature version
  would be refused by old servers, not misread).
- `indexed` is a new column of the registry and a new field property in snapshots and the MCP schema description; old
  snapshots deserialize with `false`.
- Usage counters are per node and lost on restart, by design ("a hint about the live workload, not a history"); with
  several nodes the answers differ per node.
- **Not solved here:** `created_at` / `updated_at` cannot be indexed (system columns), so "newest first" lists and keyset
  pages sorted by them scan the table (about 100 ms at one million rows); `total_count` stays an exact `count(*)`;
  one-to-many expansion still reads all children of the requested parents and applies `limit` per parent in memory
  (the IR has no per-parent limit).

## Alternatives considered

- **Row-value comparison** `(k1, k2) > ($1, $2)`: shortest SQL and index friendly, but it cannot express mixed ASC/DESC
  keys or NULL placement; the expanded `OR` form with a redundant range on the first key can, and PostgreSQL seeks with it.
- **Signed or encrypted cursors**: cost a secret and key rotation for no security gain (see above).
- **Automatic indexes on every filtered field**: indexes are not free (write time, disk, a build that blocks writes), and
  the right set depends on data distribution; suggestions with an explicit, reviewable change fit the change-set model.
- **Keyset by a server-side snapshot (cursor tables)**: stateful, needs expiry and cleanup; stateless keyset gives up
  repeatable snapshots but never repeats or skips a row that was not changed (tested for inserts between pages).
- **Estimated `total_count`** (planner statistics, as PostgREST's `Prefer: count=planned`): not built; it would add a
  field to all three protocols for a number that is only occasionally needed. Open.
