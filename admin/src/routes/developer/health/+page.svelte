<script lang="ts">
  import { goto } from '$app/navigation';
  import { describeError } from '#lib/api/errors.ts';
  import { saveHandoff } from '#lib/agent/handoff.ts';
  import AdminOnly from '#lib/components/AdminOnly.svelte';
  import Orbit from '#lib/components/Orbit.svelte';
  import { Alert, Badge, Button, DataTable, PageHeader, Spinner } from '#lib/components/kit/index.ts';
  import LineChart from '#lib/components/monitoring/LineChart.svelte';
  import Segmented from '#lib/components/monitoring/Segmented.svelte';
  import { poll } from '#lib/components/monitoring/poll.ts';
  import {
    DEPENDENCIES, RANGES, change, clock, getHealth, lasting, metricName, roleHelp, roleName, ruleText,
    show, timeOf, verdict, type Health, type RangeName, type Service
  } from '#lib/monitoring.ts';
  import { auth } from '#lib/stores/auth.svelte.ts';

  let range = $state<RangeName>('24h');
  let health = $state.raw<Health>();
  let shownRange = $state<RangeName>('24h');
  let failed = $state('');
  let busy = $state(false);
  let picked = $state('requests');
  let now = $state(Date.now());

  async function load(which: RangeName, signal?: AbortSignal) {
    busy = true;
    try {
      const next = await getHealth(which);
      if (signal?.aborted || which !== range) return;
      health = next;
      shownRange = which;
      failed = '';
    } catch (e) {
      if (!signal?.aborted) failed = describeError(e);
    } finally {
      busy = false;
      now = Date.now();
    }
  }

  $effect(() => {
    if (!auth.isAdmin) return;
    const which = range;
    return poll((signal) => load(which, signal), 15_000);
  });
  $effect(() => {
    const timer = setInterval(() => (now = Date.now()), 5_000);
    return () => clearInterval(timer);
  });

  const says = $derived(health ? verdict(health) : null);
  const metric = $derived(health?.metrics.find((m) => m.id === picked) ?? health?.metrics[0]);
  const times = $derived(
    health && metric
      ? metric.points.map((_, i, all) => clock(timeOf(health!, i, all.length), shownRange))
      : []
  );
  const open = $derived(health?.alerts.filter((a) => !a.resolved_at) ?? []);
  const closed = $derived(health?.alerts.filter((a) => a.resolved_at).slice(0, 3) ?? []);
  const ready = $derived(health?.services.reduce((n, s) => n + alive(s), 0) ?? 0);
  const age = $derived.by(() => {
    if (!health) return 'Refresh';
    const secs = Math.round((now - Date.parse(health.generated_at)) / 1000);
    return secs < 10 ? 'Updated just now' : secs < 90 ? `Updated ${secs} seconds ago` : `Updated ${Math.round(secs / 60)} min ago`;
  });

  const alive = (s: Service) => s.nodes.filter((n) => n.alive).length;
  const STATES = { ok: ['ok', 'Running'], warn: ['warn', 'Node missing'], down: ['danger', 'Down'] } as const;
  const LINKS = { up: ['ok', 'Connected'], down: ['danger', 'Not answering'], off: ['neutral', 'Not set up'] } as const;

  function ask() {
    if (!health || !says) return;
    const facts = health.services.map((s) =>
      `${roleName(s.role)}: ${alive(s)} of ${s.nodes.length} nodes, response time ${show(s.latency_p95, 'ms')}, errors ${show(s.error_rate, 'percent')}`);
    saveHandoff(`Our monitoring says: "${says.title}. ${says.text}" ${facts.join('. ')}. What should I check first?`);
    void goto('/agent');
  }
</script>

<svelte:head><title>Health · Contentera</title></svelte:head>
<AdminOnly>
  <PageHeader title="Health">
    {#snippet actions()}
      <Segmented label="Period" options={RANGES} value={range} onpick={(r) => (range = r)} />
      <Button {busy} busyLabel="Refreshing" onclick={() => load(range)}>{age}</Button>
    {/snippet}
  </PageHeader>
  {#if failed}<Alert tone="danger">Could not read the monitoring data: {failed}</Alert>{/if}
  {#if !health || !says || !metric}
    {#if !failed}<Spinner label="Loading the health data" />{/if}
  {:else}
    <div class="stack" data-testid="health">
      <section class="hero" aria-label="Current state" data-testid="verdict" data-status={health.status}>
        <div class="orbit"><Orbit /></div>
        <h2>{says.title}</h2>
        <p>{says.text}</p>
        <div class="buttons">
          <a href="/developer/logs?level=error,warn">See what happened</a>
          <button type="button" onclick={ask}>Ask the assistant</button>
        </div>
      </section>

      <div class="tiles">
        {#each health.metrics as m (m.id)}
          <button type="button" class="tile" aria-pressed={m.id === metric.id} onclick={() => (picked = m.id)}>
            <span class="muted">{metricName(m.id)}</span>
            <strong>{show(m.now, m.unit)}</strong>
            <small>{change(m, shownRange)}</small>
          </button>
        {/each}
      </div>

      <div class="two">
        <section class="panel">
          <div class="head">
            <h2>{metricName(metric.id)}</h2>
            <div class="legend">
              <span><i style:background="var(--chart-1)"></i>Now</span>
              <span><i style:background="var(--chart-quiet)"></i>Period before</span>
            </div>
          </div>
          <LineChart
            label="{metricName(metric.id)} over time"
            unit={metric.unit}
            {times}
            lines={[
              { label: 'before', color: 'var(--chart-quiet)', points: metric.previous, quiet: true },
              { label: 'now', color: 'var(--chart-1)', points: metric.points, wash: true }
            ]}
          />
        </section>
        <section class="panel">
          <div class="head"><h2>Alerts</h2><a href="/developer/metrics">Manage</a></div>
          {#each open as a (a.id)}
            <div class="alert" data-testid="open-alert">
              <Badge tone="warn">For {lasting(a.opened_at, now)}</Badge>
              <strong>{ruleText(a)}</strong>
              <small>It was {show(a.value, health.metrics.find((m) => m.id === a.metric)?.unit ?? 'count')} when the alert started.</small>
            </div>
          {:else}
            <p class="muted">No alert is open.</p>
          {/each}
          {#each closed as a (a.id)}
            <small class="closed">Ended: {ruleText(a)}, {lasting(a.resolved_at ?? '', now)} ago, after {lasting(a.opened_at, Date.parse(a.resolved_at ?? ''))}.</small>
          {/each}
        </section>
      </div>

      <section class="panel">
        <div class="head"><h2>Services</h2><span class="muted">{ready} {ready === 1 ? 'node' : 'nodes'} ready</span></div>
        <DataTable
          caption="Services"
          testid="services"
          rowKey={(s) => s.role}
          rows={health.services}
          emptyText="No service has reported yet."
          columns={[
            { key: 'role', label: 'Service' },
            { key: 'state', label: 'State' },
            { key: 'requests', label: 'Requests/min', align: 'end' },
            { key: 'latency_p95', label: 'Response time', align: 'end' },
            { key: 'error_rate', label: 'Errors', align: 'end' },
            { key: 'nodes', label: 'Nodes ready', align: 'end' }
          ]}
        >
          {#snippet cell(s, col)}
            {#if col.key === 'role'}<b>{roleName(s.role)}</b><br /><small>{roleHelp(s.role)}</small>
            {:else if col.key === 'state'}<Badge tone={STATES[s.state][0]}>{STATES[s.state][1]}</Badge>
            {:else if col.key === 'requests'}{show(s.requests, 'per_minute')}
            {:else if col.key === 'latency_p95'}{show(s.latency_p95, 'ms')}
            {:else if col.key === 'error_rate'}{show(s.error_rate, 'percent')}
            {:else}<span title={s.nodes.map((n) => n.node_id).join(', ')}>{alive(s)} of {s.nodes.length}</span>{/if}
          {/snippet}
        </DataTable>
      </section>

      <div class="two even">
        <section class="panel">
          <h2>Data and connections</h2>
          <dl>
            <div>
              <dt><b>PostgreSQL</b><small>{health.database.connections == null ? 'Not measured yet' : `${show(health.database.connections, 'count')} of ${health.database.max_connections} connections, ${show(health.database.size_bytes, 'bytes')}`}</small></dt>
              <dd><Badge tone="ok">Connected</Badge></dd>
            </div>
            {#each DEPENDENCIES as d (d.id)}
              {@const [tone, text] = LINKS[health.dependencies[d.id]]}
              <div><dt><b>{d.label}</b><small>{d.help}</small></dt><dd><Badge {tone}>{text}</Badge></dd></div>
            {/each}
            <div><dt><b>Backups</b><small>Contentera cannot see your backups yet. Check them where they run.</small></dt><dd><Badge>Not tracked</Badge></dd></div>
          </dl>
        </section>
        <section class="panel">
          <div class="head"><h2>Agents, last 24 hours</h2><a href="/agents">All agents</a></div>
          {#if health.agents.tools.length === 0}
            <p class="muted">No agent has used a tool in the last 24 hours.</p>
          {:else}
            <h3>Most used tools</h3>
            <dl>
              {#each health.agents.tools as x (x.name)}
                <div><dt><code>{x.name}</code><small>{show(x.p95_ms, 'ms')}{x.unsuccessful ? `, ${x.unsuccessful} did not work` : ''}</small></dt><dd>{x.calls.toLocaleString('en')}</dd></div>
              {/each}
            </dl>
            {#if health.agents.agents.length}
              <h3>Busiest agents</h3>
              <dl>
                {#each health.agents.agents as x (x.id)}
                  <div><dt><b>{x.name}</b><small>{x.max_calls_per_day == null ? 'No daily limit' : `Limit ${x.max_calls_per_day.toLocaleString('en')} a day`}</small></dt><dd>{x.calls.toLocaleString('en')}</dd></div>
                {/each}
              </dl>
            {/if}
          {/if}
        </section>
      </div>
    </div>
  {/if}
</AdminOnly>

<style>
  .stack { display:grid; gap:20px; font-variant-numeric:tabular-nums; }
  .stack > *, .two > * { min-width:0; }
  .hero { position:relative; overflow:hidden; isolation:isolate; display:flex; flex-direction:column; justify-content:center; gap:10px; min-height:212px; padding:clamp(28px,3.5vw,52px); border-radius:var(--radius-hero); background:var(--ink); color:var(--ink-text); }
  .hero h2 { margin:0; font:600 var(--text-hero)/1.08 var(--display-font); letter-spacing:var(--tracking-hero); max-width:60%; }
  .hero p { margin:0 0 8px; color:var(--ink-muted); font-size:var(--text-card); max-width:480px; }
  .orbit { position:absolute; right:0; top:0; height:100%; width:46%; z-index:-1; }
  .buttons { display:flex; flex-wrap:wrap; gap:10px; }
  .buttons > * { display:inline-flex; align-items:center; min-height:44px; padding:0 20px; border:0; border-radius:var(--radius-pill); background:var(--accent); color:var(--accent-on); font:500 var(--text-control) var(--font-sans); text-decoration:none; }
  .buttons button { background:var(--ink-chip); border:1px solid var(--ink-border); }
  .tiles { display:grid; grid-template-columns:repeat(4,minmax(0,1fr)); gap:20px; }
  .tile, .panel { background:var(--surface); border:1px solid transparent; border-radius:var(--radius-card); box-shadow:var(--shadow); padding:24px; }
  .tile { display:flex; flex-direction:column; gap:4px; text-align:left; color:var(--text); white-space:normal; height:auto; align-items:flex-start; }
  .tile[aria-pressed='true'] { border-color:var(--chart-1); box-shadow:0 0 0 1px var(--chart-1); }
  .tile strong { font-size:1.875rem; line-height:1.2; letter-spacing:-.03em; }
  small { font-size:var(--text-sm); color:var(--text-muted); font-weight:400; }
  .two { display:grid; grid-template-columns:minmax(0,1.8fr) minmax(0,1fr); gap:20px; }
  .two.even { grid-template-columns:repeat(2,minmax(0,1fr)); }
  .head { display:flex; flex-wrap:wrap; justify-content:space-between; align-items:center; gap:8px 20px; margin-bottom:12px; }
  .panel h2 { margin:0; font-size:var(--text-lg); }
  .panel h3 { margin:18px 0 0; font-size:var(--text-sm); color:var(--text-muted); }
  .legend { display:flex; gap:16px; font-size:var(--text-sm); color:var(--text-muted); }
  .legend span { display:inline-flex; align-items:center; gap:7px; }
  .legend i { width:14px; height:2px; }
  .alert { display:flex; flex-direction:column; align-items:flex-start; gap:4px; padding:13px 0; border-top:1px solid var(--border-soft); }
  .closed { display:block; padding-top:12px; border-top:1px solid var(--border-soft); margin-top:12px; }
  .panel :global(.table-wrap) { background:none; border-radius:0; box-shadow:none; }
  dl { margin:0; }
  dl > div { display:flex; justify-content:space-between; align-items:center; gap:14px; padding:12px 0; border-bottom:1px solid var(--border-soft); }
  dl > div:last-child { border-bottom:0; padding-bottom:0; }
  dt { min-width:0; overflow-wrap:anywhere; }
  dt small { display:block; }
  dd { margin:0; font-weight:var(--weight-strong); flex:none; }
  @media (max-width:1000px) { .two, .two.even { grid-template-columns:minmax(0,1fr); } .tiles { grid-template-columns:repeat(2,minmax(0,1fr)); } }
  @media (max-width:700px) { .hero { padding:28px 24px; } .hero h2 { max-width:none; } .orbit { opacity:.35; } .tiles { gap:12px; } .tile, .panel { padding:18px; } }
</style>
