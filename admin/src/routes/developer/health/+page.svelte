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

  const panelClass =
    'min-w-0 rounded-lg border border-transparent bg-panel p-6 shadow-card max-[700px]:p-4.5 [&_.table-wrap]:rounded-none [&_.table-wrap]:bg-transparent [&_.table-wrap]:shadow-none';
  const headClass = 'mb-3 flex flex-wrap items-center justify-between gap-x-5 gap-y-2';
  const boxClass =
    'flex items-center justify-between gap-3.5 border-b border-line-soft px-0 py-3 last:border-b-0 last:pb-0';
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
    <div class="grid gap-5 tabular-nums" data-testid="health">
      <section class="hero relative isolate flex min-h-53 min-w-0 flex-col justify-center gap-2.5 overflow-hidden rounded-2xl bg-ink p-[clamp(28px,3.5vw,52px)] text-ink-text max-[700px]:px-6 max-[700px]:py-7" aria-label="Current state" data-testid="verdict" data-status={health.status}>
        <div class="absolute top-0 right-0 -z-1 h-full w-[46%] max-[700px]:opacity-35"><Orbit /></div>
        <h2 class="m-0 max-w-[60%] font-display text-hero leading-[1.08] font-semibold tracking-hero normal-nums max-[700px]:max-w-none">{says.title}</h2>
        <p class="mx-0 mt-0 mb-2 max-w-120 text-card text-ink-muted">{says.text}</p>
        <div class="flex flex-wrap gap-2.5">
          <a class="inline-flex min-h-11 items-center rounded-pill border-0 bg-accent px-5 py-0 font-sans text-control leading-[normal] font-medium text-on-accent normal-nums no-underline" href="/developer/logs?level=error,warn">See what happened</a>
          <button class="inline-flex min-h-11 items-center rounded-pill border border-ink-line bg-ink-chip px-5 py-0 font-sans text-control leading-[normal] font-medium text-on-accent normal-nums no-underline" type="button" onclick={ask}>Ask the assistant</button>
        </div>
      </section>

      <div class="grid min-w-0 grid-cols-4 gap-5 max-lg:grid-cols-2 max-[700px]:gap-3">
        {#each health.metrics as m (m.id)}
          <button type="button" class="flex h-auto flex-col items-start gap-1 rounded-lg border border-transparent bg-panel p-6 text-left whitespace-normal text-fg shadow-card hover:not-disabled:bg-line-soft aria-pressed:border-chart-1 aria-pressed:shadow-[0_0_0_1px_var(--color-chart-1)] max-[700px]:p-4.5" aria-pressed={m.id === metric.id} onclick={() => (picked = m.id)}>
            <span class="text-muted">{metricName(m.id)}</span>
            <strong class="text-[1.875rem] leading-[1.2] tracking-heading">{show(m.now, m.unit)}</strong>
            <small class="text-sm font-normal text-muted">{change(m, shownRange)}</small>
          </button>
        {/each}
      </div>

      <div class="grid min-w-0 grid-cols-[minmax(0,1.8fr)_minmax(0,1fr)] gap-5 max-lg:grid-cols-1">
        <section class={panelClass}>
          <div class={headClass}>
            <h2 class="m-0 text-lg">{metricName(metric.id)}</h2>
            <div class="flex gap-4 text-sm text-muted">
              <span class="inline-flex items-center gap-1.75"><i class="h-0.5 w-3.5" style:background="var(--color-chart-1)"></i>Now</span>
              <span class="inline-flex items-center gap-1.75"><i class="h-0.5 w-3.5" style:background="var(--color-chart-quiet)"></i>Period before</span>
            </div>
          </div>
          <LineChart
            label="{metricName(metric.id)} over time"
            unit={metric.unit}
            {times}
            lines={[
              { label: 'before', color: 'var(--color-chart-quiet)', points: metric.previous, quiet: true },
              { label: 'now', color: 'var(--color-chart-1)', points: metric.points, wash: true }
            ]}
          />
        </section>
        <section class={panelClass}>
          <div class={headClass}><h2 class="m-0 text-lg">Alerts</h2><a href="/developer/metrics">Manage</a></div>
          {#each open as a (a.id)}
            <div class="flex flex-col items-start gap-1 border-t border-line-soft py-3.25" data-testid="open-alert">
              <Badge tone="warn">For {lasting(a.opened_at, now)}</Badge>
              <strong>{ruleText(a)}</strong>
              <small class="text-sm font-normal text-muted">It was {show(a.value, health.metrics.find((m) => m.id === a.metric)?.unit ?? 'count')} when the alert started.</small>
            </div>
          {:else}
            <p class="text-muted">No alert is open.</p>
          {/each}
          {#each closed as a (a.id)}
            <small class="mt-3 block border-t border-line-soft pt-3 text-sm font-normal text-muted">Ended: {ruleText(a)}, {lasting(a.resolved_at ?? '', now)} ago, after {lasting(a.opened_at, Date.parse(a.resolved_at ?? ''))}.</small>
          {/each}
        </section>
      </div>

      <section class={panelClass}>
        <div class={headClass}><h2 class="m-0 text-lg">Services</h2><span class="text-muted">{ready} {ready === 1 ? 'node' : 'nodes'} ready</span></div>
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
            {#if col.key === 'role'}<b>{roleName(s.role)}</b><br /><small class="text-sm font-normal text-muted">{roleHelp(s.role)}</small>
            {:else if col.key === 'state'}<Badge tone={STATES[s.state][0]}>{STATES[s.state][1]}</Badge>
            {:else if col.key === 'requests'}{show(s.requests, 'per_minute')}
            {:else if col.key === 'latency_p95'}{show(s.latency_p95, 'ms')}
            {:else if col.key === 'error_rate'}{show(s.error_rate, 'percent')}
            {:else}<span title={s.nodes.map((n) => n.node_id).join(', ')}>{alive(s)} of {s.nodes.length}</span>{/if}
          {/snippet}
        </DataTable>
      </section>

      <div class="grid min-w-0 grid-cols-2 gap-5 max-lg:grid-cols-1">
        <section class={panelClass}>
          <h2 class="m-0 text-lg">Data and connections</h2>
          <dl class="m-0">
            <div class={boxClass}>
              <dt class="min-w-0 wrap-anywhere"><b>PostgreSQL</b><small class="block text-sm font-normal text-muted">{health.database.connections == null ? 'Not measured yet' : `${show(health.database.connections, 'count')} of ${health.database.max_connections} connections, ${show(health.database.size_bytes, 'bytes')}`}</small></dt>
              <dd class="m-0 flex-none font-semibold"><Badge tone="ok">Connected</Badge></dd>
            </div>
            {#each DEPENDENCIES as d (d.id)}
              {@const [tone, text] = LINKS[health.dependencies[d.id]]}
              <div class={boxClass}><dt class="min-w-0 wrap-anywhere"><b>{d.label}</b><small class="block text-sm font-normal text-muted">{d.help}</small></dt><dd class="m-0 flex-none font-semibold"><Badge {tone}>{text}</Badge></dd></div>
            {/each}
            <div class={boxClass}>
              <dt class="min-w-0 wrap-anywhere"><b>Backups</b><small class="block text-sm font-normal text-muted">{!health.backups ? 'Contentera makes none' : health.backups.last ? `The last one is ${lasting(health.backups.last, now)} old` : 'None yet'}</small></dt>
              <dd class="m-0 flex-none font-semibold"><a href="/developer/backups">{health.backups ? 'See all' : 'Set up'}</a></dd>
            </div>
          </dl>
        </section>
        <section class={panelClass}>
          <div class={headClass}><h2 class="m-0 text-lg">Agents, last 24 hours</h2><a href="/agents">All agents</a></div>
          {#if health.agents.tools.length === 0}
            <p class="text-muted">No agent has used a tool in the last 24 hours.</p>
          {:else}
            <h3 class="mx-0 mt-4.5 mb-0 text-sm text-muted">Most used tools</h3>
            <dl class="m-0">
              {#each health.agents.tools as x (x.name)}
                <div class={boxClass}><dt class="min-w-0 wrap-anywhere"><code>{x.name}</code><small class="block text-sm font-normal text-muted">{show(x.p95_ms, 'ms')}{x.unsuccessful ? `, ${x.unsuccessful} did not work` : ''}</small></dt><dd class="m-0 flex-none font-semibold">{x.calls.toLocaleString('en')}</dd></div>
              {/each}
            </dl>
            {#if health.agents.agents.length}
              <h3 class="mx-0 mt-4.5 mb-0 text-sm text-muted">Busiest agents</h3>
              <dl class="m-0">
                {#each health.agents.agents as x (x.id)}
                  <div class={boxClass}><dt class="min-w-0 wrap-anywhere"><b>{x.name}</b><small class="block text-sm font-normal text-muted">{x.max_calls_per_day == null ? 'No daily limit' : `Limit ${x.max_calls_per_day.toLocaleString('en')} a day`}</small></dt><dd class="m-0 flex-none font-semibold">{x.calls.toLocaleString('en')}</dd></div>
                {/each}
              </dl>
            {/if}
          {/if}
        </section>
      </div>
    </div>
  {/if}
</AdminOnly>
