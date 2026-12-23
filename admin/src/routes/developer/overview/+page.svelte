<script lang="ts">
  import Orbit from '#lib/components/Orbit.svelte';
  import { untrack } from 'svelte';
  import { api, baseUrl, mockFetch } from '#lib/api/index.ts';
  import { Alert, Badge, Button, EmptyState, PageHeader } from '#lib/components/kit/index.ts';
  import { auth } from '#lib/stores/auth.svelte.ts';
  import { activitySnapshot, probe, rate, t, type Sample } from '#lib/overview.ts';

  const number = new Intl.NumberFormat('en', { maximumFractionDigits: 1 });
  const weekday = new Intl.DateTimeFormat('en', { weekday: 'short', timeZone: 'UTC' });
  const bases = mockFetch ? ['http://mock.contentera.invalid'] : [...new Set(
    ((import.meta.env.VITE_CONTENTERA_MONITOR_URLS as string) || baseUrl).split(',')
      .map(url => url.trim().replace(/\/+$/, '')).filter(Boolean)
  )];
  let sample = $state.raw<Sample>();
  let history = $state.raw<{ time: number; value: number | null }[]>([]);
  let audit = $state.raw<Awaited<ReturnType<typeof activitySnapshot>>>();
  let minutes = $state(15);
  let busy = $state(false);
  let refresh = $state(() => {});

  $effect(() => {
    if (!auth.isAdmin) return;
    const controller = new AbortController();
    const { signal } = controller;
    let nextAudit = 0;
    let pending = false;
    let timer: ReturnType<typeof setTimeout>;
    async function poll(manual = false) {
      if (pending || signal.aborted || document.hidden) return;
      pending = true;
      busy = manual || !sample;
      const monitoring = Promise.all(bases.map(url =>
        probe(url, mockFetch ?? fetch, AbortSignal.any([signal, AbortSignal.timeout(8000)]))
      )).then(nodes => {
        if (signal.aborted) return;
        const current = { time: Date.now(), nodes };
        if (sample) history = [
          ...history.filter(p => current.time - p.time < 3600000),
          { time: current.time, value: rate(sample, current) }
        ];
        sample = current;
      });
      if (manual || Date.now() >= nextAudit) {
        nextAudit = Date.now() + 60000;
        const snapshot = await activitySnapshot(async query =>
          (await api.request('GET', '/activity', { query })).body, new Date());
        if (!signal.aborted) audit = snapshot;
      }
      await monitoring;
      if (signal.aborted) return;
      busy = pending = false;
      clearTimeout(timer);
      timer = setTimeout(poll, history.length ? 10000 : 2500);
    }
    sample = audit = undefined;
    history = [];
    refresh = () => void poll(true);
    const resume = () => void poll();
    document.addEventListener('visibilitychange', resume);
    untrack(resume);
    return () => {
      controller.abort();
      clearTimeout(timer);
      document.removeEventListener('visibilitychange', resume);
    };
  });

  const calls = $derived(audit?.calls);
  const days = $derived(audit?.runs);
  const total = $derived(days?.reduce((sum,d) => sum + d.count, 0) ?? 0);
  const highest = $derived(Math.max(1, ...days?.map(d => d.count) ?? []));
  const latest = $derived(history.at(-1)?.value);
  const points = $derived(history.filter(p => (sample?.time ?? 0) - p.time <= minutes * 60000));
  const values = $derived(points.flatMap(p => p.value == null ? [] : [p.value]));
  const peak = $derived(Math.max(0, ...values));
  const span = $derived(Math.max(10000, (sample?.time ?? 0) - (points[0]?.time ?? 0)));
  const segments = $derived.by(() => {
    const groups: { x: number; y: number }[][] = [];
    for (const [i,p] of points.entries()) {
      if (p.value == null) continue;
      if (points[i-1]?.value == null) groups.push([]);
      groups[groups.length-1].push({
        x: 600 * (1 - ((sample?.time ?? 0) - p.time) / span),
        y: 148 - 140*p.value/Math.max(1,peak)
      });
    }
    return groups;
  });
  const none = t('No data yet');
  const scope = $derived(calls ? calls.total + (calls.total === 1 ? t(' tool call in 24 hours') : t(' tool calls in 24 hours')) : t('Activity unavailable'));
  const tiles = $derived([
    [t('P95 latency'), calls?.total ? calls.p95 + t(' ms') : none, scope],
    [t('Error rate'), calls?.total ? number.format(100*calls.errors/calls.total) + '%' : none, scope],
    [t('Agent runs today'), days ? String(days[6].count) : none, t('Proposals since 00:00 UTC')],
    [t('MCP requests/min'), latest == null ? none : number.format(latest), t('Latest sample interval')]
  ]);

  const sectionClass = 'rounded-lg bg-panel p-6 wrap-anywhere shadow-card @max-[768px]:col-span-full';
  const graphicClass = 'mx-0 mt-4 mb-2 block w-full overflow-visible fill-current text-(--chart)';
  const roleClass = 'rounded-[24px] bg-selected px-2.5 py-1.25 text-xs font-label text-link';
  const linkClass =
    'inline-flex min-h-11 items-center rounded-[30px] border border-line-soft bg-panel px-4 py-0 text-control font-medium text-link no-underline hover:bg-selected';
</script>

<svelte:head><title>{t('Developer overview')} · Contentera</title></svelte:head>
{#if !auth.isAdmin}
  <Alert tone="warn">{t('Administrator access required.')}</Alert>
{:else}
  <PageHeader title={t('Developer overview')} description={t('Service health and MCP activity')}>
    {#snippet actions()}
      <Button busy={busy} onclick={refresh}>{t('Refresh')}</Button>
    {/snippet}
  </PageHeader>
  {#if audit && (!calls || !days)}
    <Alert tone="warn">{t('Some activity could not be loaded. Refresh to retry.')}</Alert>
  {/if}
  <section class="relative isolate mb-5 overflow-hidden rounded-2xl bg-ink p-[clamp(28px,3.5vw,52px)] wrap-anywhere text-ink-text shadow-card"><div class="absolute top-[-35%] right-0 -z-1 h-[170%] w-[45%] max-[700px]:opacity-40"><Orbit/></div>Agent tool calls · last 24 hours<strong class="my-3 block text-hero leading-[1.08] font-semibold tracking-hero">{calls?calls.total.toLocaleString():none}</strong><span>Agent runs today · {days?days[6].count:none}</span></section>
  <div class="@container grid grid-cols-[minmax(0,1.65fr)_minmax(0,1fr)] gap-5 tabular-nums [--chart:var(--color-chart-1)]">
    <div class="tiles col-span-full grid grid-cols-4 gap-5 @max-[768px]:grid-cols-2">
      {#each tiles as [label,value,hint] (label)}
        <section class="rounded-lg bg-panel p-6 wrap-anywhere shadow-card"><h2 class="m-0 text-sm font-normal tracking-normal text-muted">{label}</h2><strong class="my-2 block text-[1.875rem] leading-[1.2] font-semibold tracking-heading [&.empty]:text-card" class:empty={value === none}>{value}</strong><small class="text-sm text-muted">{hint}</small></section>
      {/each}
    </div>
    <section class={sectionClass}>
      <header class="flex flex-wrap items-center justify-between gap-2">
        <h2 class="m-0 text-lg">{t('MCP requests per minute')}</h2>
        <select class="w-auto text-sm" aria-label={t('Request history')} bind:value={minutes}>
          {#each [5,15,60] as n (n)}<option value={n}>{t('Last ')}{n}{t(' min')}</option>{/each}
        </select>
      </header>
      {#if values.length}
        <p class="mx-0 my-2 text-sm text-muted">{t('Peak ')}{number.format(peak)}{t(' / min · Live samples since opening this page')}</p>
        <svg class={graphicClass} viewBox="-48 0 655 160" role="img" aria-label={t('Live MCP request rate')}>
          {#each [8,43,78,113,148] as y (y)}
            <path d={'M0 '+y+'H600'} stroke="var(--color-line)" />
          {/each}
          <text class="fill-fg text-field [text-anchor:middle]" x="-24" y="14">{number.format(Math.max(1,peak))}</text>
          <text class="fill-fg text-field [text-anchor:middle]" x="-24" y="152">0</text>
          {#each segments as segment (segment)}
            {@const line = segment.map(p => p.x + ',' + p.y).join(' ')}
            <polygon points={segment[0].x+',148 '+line+' '+segment[segment.length-1].x+',148'} opacity=".1" />
            <polyline points={line} stroke="currentColor" stroke-width="3" fill="none" />
            {#each segment as point (point)}
              <circle cx={point.x} cy={point.y} r={points.length > 50 ? 1 : 4} />
            {/each}
          {/each}
        </svg>
        <footer class="flex flex-wrap items-center justify-between gap-2 text-sm text-muted"><span>{Math.round(span/1000)}{t(' seconds ago')}</span><span>{t('Now')}</span></footer>
      {:else}
        <EmptyState title={none} description={t('Waiting for two consecutive MCP counter readings.')} />
      {/if}
    </section>
    <section class={sectionClass}>
      <h2 class="m-0 text-lg">{t('Services')}</h2>
      {#each sample?.nodes ?? [] as node,i (bases[i])}
        <div class="mt-4 border-t border-line-soft pt-4">
          <header class="mb-2 flex flex-wrap items-center justify-between gap-2"><span class={roleClass}>{node.role}</span><b class="flex-1">{node.id}</b><Badge tone={node.status === 'Healthy' ? 'ok' : node.status === 'Unavailable' ? 'danger' : 'warn'}>{t(node.status)}</Badge></header>
          {#if node.version != null}<small class="text-sm text-muted">{t('Schema v')}{node.version}</small>{/if}
          {#if node.requests != null}<p class="mx-0 my-2 text-sm text-muted">{node.requests}{t(' MCP requests')}{node.inFlight != null ? ' · '+ node.inFlight + t(' in flight') : ''}</p>{/if}
          {#if node.connections != null}<small class="text-sm text-muted">{node.connections}{t(' DB connections')}{node.idle != null ? ' · '+ node.idle + t(' idle') : ''}</small>{/if}
          {#if node.issues.length}<Alert tone="warn">{node.issues.map(t).join(' · ')}</Alert>{/if}
        </div>
      {/each}
    </section>
    <section class={sectionClass}>
      <h2 class="m-0 text-lg">{t('Agent runs · last 7 days')}</h2>
      {#if days && total}
        <p class="mx-0 my-2 text-sm text-muted">{total}{t(' change sets proposed by agents · UTC')}</p>
        <svg class={graphicClass} viewBox="0 0 560 184" role="img" aria-label={t('Agent runs by day') + ' ' + days.map(d => weekday.format(new Date(d.date)) + ' ' + d.count).join(', ')}>
          {#each days as day,i (day.date)}
            {@const height = day.count/highest*120}
            <g transform={'translate('+(40+i*80)+' 0)'}>
              <rect x="-20" y="30" width="40" height="120" rx="6" opacity=".08" />
              <rect x="-20" y={150-height} width="40" {height} rx="6"/>
              <text class="fill-fg text-field [text-anchor:middle]" y={142-height}>{day.count}</text>
              <text class="fill-fg text-field [text-anchor:middle]" y="177">{weekday.format(new Date(day.date))}</text>
            </g>
          {/each}
        </svg>
      {:else}
        <EmptyState title={none} description={t('Agent proposals appear here for the last seven UTC days.')} />
      {/if}
    </section>
    <section class={sectionClass}>
      <h2 class="m-0 text-lg">{t('Top MCP tools by calls')}</h2>
      <p class="mx-0 my-2 text-sm text-muted">{t('Latest 100 capability calls · 24h')}</p>
      {#if calls?.total}
        {#each calls.top as [name,count], i (name)}
          <div class="mt-4 flex flex-wrap items-center justify-between gap-2 border-t border-line-soft pt-4"><span class={roleClass}>{i+1}</span><code class="min-w-0 flex-1">{name}</code><b>{count}</b></div>
        {/each}
      {:else}
        <EmptyState title={none} description={t('Audited MCP calls populate rankings, latency and error rate.')} />
      {/if}
    </section>
  </div>
  <nav class="my-5 flex flex-wrap gap-2.5" aria-label="Developer shortcuts">
    <a class={linkClass} href="/agents">Agent settings</a><a class={linkClass} href="/developer/mcp">MCP connections</a><a class={linkClass} href="/developer/evals">Evaluation reports</a>
  </nav>
{/if}
