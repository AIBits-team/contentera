# Monitor one Contentera node

This optional Compose overlay adds Prometheus and Grafana to the local app profile.
It uses the existing server's `/metrics` endpoint. No server flags or database changes
are needed. Grafana listens on loopback. Prometheus stays on the Compose network.

## Use the Contentera CLI

Start the [Compose app](../../README.md#quickstart) first. Use the Rust CLI from
this checkout and the same Compose project settings you used for the app.
From the repository root, build once and enter the Grafana password you want
to use. The input command below works in Bash and Zsh.

```sh
cargo build --locked -p contentera-cli
printf 'Grafana admin password: '
read -rs GRAFANA_ADMIN_PASSWORD
printf '\n'
export GRAFANA_ADMIN_PASSWORD
./target/debug/contentera monitoring start
./target/debug/contentera monitoring status
./target/debug/contentera monitoring url
./target/debug/contentera monitoring check
```

Open the printed dashboard URL and sign in as `admin`. Set `GRAFANA_PORT` before
starting to choose a different port. The URL and check commands discover the
running port through Compose. Only start and check require the password, and
only check needs Node 22. Reuse the original password for existing installations.

Run `./target/debug/contentera monitoring stop` to stop Grafana and Prometheus
without stopping the application. If you installed the Rust binary on your PATH,
use `contentera` from any directory inside the checkout.

## Start directly with Compose

From the repository root with Docker Compose, set a separate Grafana password
in your shell. Save it locally for the login. Keep it out of source control.

```sh
export GRAFANA_ADMIN_PASSWORD="$(openssl rand -hex 24)"
docker compose -f infra/docker-compose.yml -f infra/monitoring/compose.yml --profile app up -d --build --wait grafana
```

Open [Grafana](http://127.0.0.1:3000), sign in as `admin` using the generated password
and open **Contentera · Node overview**. Set `GRAFANA_PORT` before startup if 3000
is busy. The password initializes a new Grafana database only. The overlay is for
local development and does not retain dashboard edits or history across rebuilds.

## Verify

With Node 22 and the same shell environment, run the following command.

```sh
node infra/monitoring/check.mjs
```

The check waits up to a minute for provisioning and scrapes. It compares the
provisioned dashboard with the checked-in queries, runs them through Grafana and
requires one numeric result per query and a successful scrape. If it fails, check
the password, port and Compose logs for Grafana, Prometheus and Contentera.

## Read the panels

- **Metrics scrape** indicates whether Prometheus reached the node. Use `/ready`
  for application readiness. A short drain may fall between five-second scrapes.
- **PostgreSQL connections** shows open, idle and estimated in-use connections.
  The server does not expose the configured limit here.
- **MCP throughput** counts incoming requests including rejected calls. The in-flight
  gauge samples concurrent work and can miss brief requests.
- **Schema history** tracks the version served by this node. Compare a migration
  with the rate of MCP catalogue invalidations. Both rates use one-minute windows.

The dashboard expects a single target in job `contentera` and a Prometheus data
source with UID `contentera-prom`. Multi-node aggregation and alerting are outside
this overlay.

## Stop monitoring

Leave the application and its PostgreSQL volume running.

```sh
docker compose -f infra/docker-compose.yml -f infra/monitoring/compose.yml --profile app stop grafana prometheus
```
