# Contentera load harness

Run from the repository root with stable Rust, Node 22+, Docker, OpenSSL, curl and Git.

```sh
bash bench/run.sh smoke > smoke.json
bash bench/run.sh full > full.json
```

Each invocation builds the locked release server and launches a fresh PostgreSQL 16 container on a random loopback port. The server binds to 127.0.0.1 on `BENCH_PORT` (default 18880). The script stops both processes on exit. Use a clean checkout and an idle machine with consistent power and Docker settings.

Without Docker, set `BENCH_DATABASE_URL` to an existing, empty PostgreSQL 16 database; the script then uses it instead of starting a container and leaves it in place.

| Mode | Seed posts | Seconds per workload | Measured total |
| --- | ---: | ---: | ---: |
| smoke | 1,000 | 7.5 | 30s |
| full | 10,000 | 60 | 4 min |

Each workload warms up for two seconds. Eight clients by default (`BENCH_CONCURRENCY`, 1–64) each issue a request immediately after the previous response. This measures closed-loop throughput. It does not enforce a specific arrival rate. Compare results at the same concurrency.

- **list** filters posts by score, sorts descending and returns 20 rows.
- **graphql** requests 20 posts with nested author names through a typed many-to-one relation.
- **write** inserts one event per request.
- **mixed** cycles through two lists, one nested query and one insert. Halfway through, one client adds a nullable field to posts. The report records migration duration and completed request counts at its start and end. The harness verifies the field through REST afterward.

JSON on stdout includes completed requests per second and nearest-rank latency percentiles in milliseconds through response decoding and validation. Elapsed time includes draining in-flight requests. Setup, warmup and the DDL request are excluded from the samples. The mixed time window includes the migration. HTTP, GraphQL, timeout and response-validation failures fail the run. CI uploads `benchmark-smoke` and nightly uploads `benchmark-full`.

## Repeatability

Run three times on the same machine. The comparison exits nonzero if any throughput or latency metric differs by more than 10% from its three-run mean. Inspect the reported values for noisy tail latencies. The CI smoke checks correctness without a timing threshold on shared runners.

```sh
for i in 1 2 3; do bash bench/run.sh full > "run-$i.json" || exit 1; done
node bench/compare.mjs run-{1,2,3}.json
```
