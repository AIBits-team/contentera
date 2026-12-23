<script lang="ts">
  import { describeError } from '#lib/api/errors.ts';
  import AdminOnly from '#lib/components/AdminOnly.svelte';
  import ConfirmDialog from '#lib/components/ConfirmDialog.svelte';
  import { Alert, Badge, Button, DataTable, PageHeader, Spinner, toasts } from '#lib/components/kit/index.ts';
  import LineChart, { type ChartLine } from '#lib/components/monitoring/LineChart.svelte';
  import Segmented from '#lib/components/monitoring/Segmented.svelte';
  import { poll } from '#lib/components/monitoring/poll.ts';
  import {
    RANGES, change, changeAlert, clock, createAlert, deleteAlert, getAlerts, getMetrics, lasting, metricName,
    metricUnit, paths, ruleText, show, timeOf, windowText,
    type Metric, type MetricsView, type RangeName, type Rule, type Unit
  } from '#lib/monitoring.ts';
  import { auth } from '#lib/stores/auth.svelte.ts';

  const AREAS = [
    { id: 'speed', label: 'Speed and errors' },
    { id: 'agents', label: 'Agents' },
    { id: 'data', label: 'Data' },
    { id: 'publishing', label: 'Publishing' }
  ] as const;
  type Area = (typeof AREAS)[number]['id'];
  /** A line keeps its colour whichever others are shown. */
  const COLORS: Record<string, string> = {
    rest: 'var(--color-chart-1)', graphql: 'var(--color-chart-2)', mcp: 'var(--color-chart-3)', soap: 'var(--color-chart-4)', omni: 'var(--color-chart-rest)'
  };
  const UNITS: Record<Unit, string> = { per_minute: 'a minute', ms: 'ms', percent: '%', count: '', bytes: 'GB' };
  const GB = 1024 ** 3;

  let range = $state<RangeName>('24h');
  let area = $state<Area>('speed');
  let view = $state.raw<{ data: MetricsView; range: RangeName; area: Area }>();
  let rules = $state.raw<Rule[]>([]);
  let failed = $state('');
  let picked = $state('');
  let adding = $state(false);
  let op = $state<'above' | 'below'>('above');
  let threshold = $state<number | null>(null);
  let minutes = $state(5);
  let saving = $state(false);
  let removing = $state<Rule | null>(null);

  async function loadRules() {
    rules = (await getAlerts()).rules;
  }
  $effect(() => {
    if (!auth.isAdmin) return;
    const [r, a] = [range, area];
    return poll(async (signal) => {
      try {
        const [data] = await Promise.all([getMetrics(r, a), loadRules()]);
        if (signal.aborted) return;
        view = { data, range: r, area: a };
        failed = '';
      } catch (e) {
        if (!signal.aborted) failed = describeError(e);
      }
    }, 30_000);
  });

  const metrics = $derived(view?.data.metrics ?? []);
  const metric = $derived(metrics.find((m) => m.id === picked) ?? metrics[0]);
  const lines = $derived<ChartLine[]>(
    !metric ? []
      : metric.lines.length > 1
        ? metric.lines.map((l) => ({ label: l.label, color: COLORS[l.key] ?? 'var(--color-chart-rest)', dashed: l.key === 'soap', points: l.points }))
        : [{ label: metric.lines[0]?.label ?? 'All', color: 'var(--color-chart-1)', points: metric.points, wash: true }]
  );
  const times = $derived(
    view && metric ? metric.points.map((_, i, all) => clock(timeOf(view!.data, i, all.length), view!.range)) : []
  );
  const empty = $derived(!lines.some((l) => l.points.some((p) => p != null)));
  const rule = $derived(rules.find((r) => r.metric === metric?.id && r.enabled));
  const table = $derived(
    lines.map((l, i) => {
      const seen = l.points.filter((p) => p != null);
      return {
        key: l.label,
        color: l.color,
        now: metric && metric.lines.length > 1 ? metric.lines[i].now : (metric?.now ?? null),
        last: seen.at(-1) ?? null,
        min: seen.length ? Math.min(...seen) : null,
        max: seen.length ? Math.max(...seen) : null
      };
    })
  );
  const gauge = $derived(metric ? ['count', 'bytes'].includes(metric.unit) : false);

  function spark(m: Metric) {
    const top = Math.max(0, ...m.points.map((p) => p ?? 0)) * 1.15 || 1;
    return paths(m.points, top).line || 'M0 0';
  }
  function add() {
    adding = true;
    threshold = null;
    op = 'above';
  }
  async function save(e: SubmitEvent) {
    e.preventDefault();
    if (!metric || threshold == null) return;
    saving = true;
    try {
      await createAlert({
        metric: metric.id, op, window_minutes: minutes,
        threshold: metric.unit === 'bytes' ? threshold * GB : threshold
      });
      await loadRules();
      adding = false;
      toasts.ok('Alert added');
    } catch (err) {
      toasts.error(describeError(err));
    } finally {
      saving = false;
    }
  }
  async function flip(r: Rule) {
    try {
      await changeAlert(r.id, { enabled: !r.enabled });
      await loadRules();
    } catch (err) {
      toasts.error(describeError(err));
    }
  }
  async function remove() {
    const r = removing;
    removing = null;
    if (!r) return;
    try {
      await deleteAlert(r.id);
      await loadRules();
      toasts.ok('Alert deleted');
    } catch (err) {
      toasts.error(describeError(err));
    }
  }
  function standing(r: Rule): ['ok' | 'warn' | 'neutral', string] {
    if (!r.enabled) return ['neutral', 'Off'];
    if (r.firing_since) return ['warn', `Open for ${lasting(r.firing_since, Date.now())}`];
    return r.checked_at ? ['ok', 'Within limit'] : ['neutral', 'Not checked yet'];
  }

  const panelClass =
    'min-w-0 rounded-lg border border-transparent bg-panel p-6 shadow-card max-[700px]:p-4.5 [&_.table-wrap]:rounded-none [&_.table-wrap]:bg-transparent [&_.table-wrap]:shadow-none';
  const headClass = 'mb-3 flex flex-wrap items-center justify-between gap-x-5 gap-y-2';
</script>

<svelte:head><title>Metrics · Contentera</title></svelte:head>
<AdminOnly>
  <PageHeader title="Metrics">
    {#snippet actions()}<Segmented label="Period" options={RANGES} value={range} onpick={(r) => (range = r)} />{/snippet}
  </PageHeader>
  <div class="grid gap-5 tabular-nums">
    <div class="min-w-0"><Segmented label="Area" options={AREAS} value={area} onpick={(a) => { area = a; picked = ''; adding = false; }} /></div>
    {#if failed}<Alert tone="danger">Could not read the metrics: {failed}</Alert>{/if}
    {#if view && !view.data.enabled}<Alert tone="warn">Monitoring is turned off on this server, so nothing new is measured.</Alert>{/if}
    {#if !view || !metric}
      {#if !failed}<Spinner label="Loading the metrics" />{/if}
    {:else}
      <div class="grid min-w-0 grid-cols-4 gap-5 max-lg:grid-cols-2 max-[700px]:gap-3">
        {#each metrics as m (m.id)}
          <button type="button" class="group flex h-auto flex-col items-stretch gap-1 rounded-lg border border-transparent bg-panel px-6 py-5 text-left whitespace-normal text-fg shadow-card hover:not-disabled:bg-line-soft aria-pressed:border-chart-1 aria-pressed:shadow-[0_0_0_1px_var(--color-chart-1)] max-[700px]:p-4.5" aria-pressed={m.id === metric.id} onclick={() => { picked = m.id; adding = false; }}>
            <span class="text-muted">{metricName(m.id)}</span>
            <strong class="text-[1.625rem] leading-[1.2] tracking-heading">{show(m.now, m.unit)}</strong>
            <svg class="mt-auto h-8 w-full text-chart-quiet group-aria-pressed:text-chart-1" viewBox="0 -2 100 104" preserveAspectRatio="none" aria-hidden="true"><path class="fill-none stroke-current stroke-2 [vector-effect:non-scaling-stroke]" d={spark(m)} /></svg>
          </button>
        {/each}
      </div>

      <section class={panelClass} data-testid="metric">
        <div class={headClass}>
          <div><h2 class="m-0 text-lg">{metricName(metric.id)}</h2><small class="text-sm font-normal text-muted">{metric.description}. {change(metric, view.range)}.</small></div>
          {#if !adding}<Button variant="primary" onclick={add}>Create alert</Button>{/if}
        </div>
        {#if adding}
          <form class="mb-4 flex flex-wrap items-center gap-2.5 rounded-md bg-page p-4" onsubmit={save} data-testid="alert-form">
            <span>Tell me when <b>{metricName(metric.id).toLowerCase()}</b> is</span>
            <select aria-label="Above or below" bind:value={op}><option value="above">above</option><option value="below">below</option></select>
            <input class="w-28" aria-label="Limit" type="number" min="0" step="any" required bind:value={threshold} />
            <span>{UNITS[metric.unit]} over the last</span>
            <select aria-label="Over the last" bind:value={minutes}>
              {#each [5, 15, 60] as n (n)}<option value={n}>{windowText(n)}</option>{/each}
            </select>
            <Button type="submit" variant="primary" busy={saving}>Save alert</Button>
            <Button onclick={() => (adding = false)}>Cancel</Button>
            <small class="basis-full text-sm font-normal text-muted">Open alerts show on Health and in the server log.</small>
          </form>
        {/if}
        {#if empty}
          <p class="m-0 px-0 py-12 text-center text-muted">Nothing was measured in this period.</p>
        {:else}
          {#if lines.length > 1}
            <div class="flex flex-wrap gap-x-4.5 gap-y-1.5 text-sm text-muted">{#each lines as l (l.label)}<span class="inline-flex items-center gap-2"><i class="h-0.75 w-3.5 rounded-[2px] [&.dashed]:rounded-none [&.dashed]:[mask-image:repeating-linear-gradient(to_right,#000_0_4px,transparent_4px_5px)]" class:dashed={l.dashed} style:background={l.color}></i>{l.label}</span>{/each}</div>
          {/if}
          <LineChart
            label="{metricName(metric.id)} over time"
            unit={metric.unit}
            {times}
            {lines}
            height={300}
            limit={rule?.threshold}
            limitText={rule ? `Alert ${rule.op} ${show(rule.threshold, metric.unit)}` : ''}
          />
        {/if}
      </section>

      <section class={panelClass}>
        <div class={headClass}><h2 class="m-0 text-lg">Numbers</h2><code>{metric.id}</code></div>
        <DataTable
          caption="{metricName(metric.id)} in numbers"
          rowKey={(r) => r.key}
          rows={table}
          columns={[
            { key: 'key', label: 'Source' },
            { key: 'now', label: gauge ? 'Now' : 'Whole period', align: 'end' },
            { key: 'last', label: 'Latest', align: 'end' },
            { key: 'min', label: 'Lowest', align: 'end' },
            { key: 'max', label: 'Highest', align: 'end' }
          ]}
        >
          {#snippet cell(r, col)}
            {#if col.key === 'key'}<span class="inline-flex items-center gap-2"><i class="h-0.75 w-3.5 rounded-[2px]" style:background={r.color}></i>{r.key}</span>
            {:else}{show(r[col.key as 'now' | 'last' | 'min' | 'max'], metric.unit)}{/if}
          {/snippet}
        </DataTable>
      </section>
    {/if}

    <section class={panelClass}>
      <h2 class="m-0 text-lg">Alerts</h2>
      <DataTable
        caption="Alert rules"
        testid="alert-rules"
        rowKey={(r) => r.id}
        rows={rules}
        emptyText="No alerts yet. Pick a metric and choose Create alert."
        columns={[
          { key: 'metric', label: 'When' },
          { key: 'state', label: 'State' },
          { key: 'last_value', label: 'Last value', align: 'end' },
          { key: 'actions', label: 'Actions', hideLabel: true, align: 'end' }
        ]}
      >
        {#snippet cell(r, col)}
          {#if col.key === 'metric'}<b>{ruleText(r)}</b><br /><small class="text-sm font-normal text-muted">Over the last {windowText(r.window_minutes)}</small>
          {:else if col.key === 'state'}{@const [tone, text] = standing(r)}<Badge {tone}>{text}</Badge>
          {:else if col.key === 'last_value'}{show(r.last_value, metricUnit(r.metric))}
          {:else}
            <span class="inline-flex gap-2">
              <Button size="sm" aria-label="Turn {r.enabled ? 'off' : 'on'}: {ruleText(r)}" onclick={() => flip(r)}>Turn {r.enabled ? 'off' : 'on'}</Button>
              <Button size="sm" aria-label="Delete: {ruleText(r)}" onclick={() => (removing = r)}>Delete</Button>
            </span>
          {/if}
        {/snippet}
      </DataTable>
    </section>
  </div>
  <ConfirmDialog open={!!removing} title="Delete this alert?" confirmLabel="Delete" danger onconfirm={remove} oncancel={() => (removing = null)}>
    <p>{removing ? ruleText(removing) : ''}. Its history is deleted too.</p>
  </ConfirmDialog>
</AdminOnly>
