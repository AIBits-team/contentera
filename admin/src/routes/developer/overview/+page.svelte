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
  const scope = $derived(calls ? t('Sample size · ') + calls.total + t(' / 24h') : t('Activity unavailable'));
  const tiles = $derived([
    [t('P95 latency'), calls?.total ? calls.p95 + t(' ms') : none, scope],
    [t('Error rate'), calls?.total ? number.format(100*calls.errors/calls.total) + '%' : none, scope],
    [t('Agent runs today'), days ? String(days[6].count) : none, t('Proposals since 00:00 UTC')],
    [t('MCP requests/min'), latest == null ? none : number.format(latest), t('Latest sample interval')]
  ]);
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
  <section class="pulse"><div><Orbit/></div>Requests · last 24 hours<strong>{calls?calls.total.toLocaleString():none}</strong><span>Agent runs today · {days?days[6].count:none}</span></section>
  <div class="overview">
    <div class="tiles">
      {#each tiles as [label,value,hint] (label)}
        <section><h2>{label}</h2><strong class:empty={value === none}>{value}</strong><small>{hint}</small></section>
      {/each}
    </div>
    <section>
      <header>
        <h2>{t('MCP requests per minute')}</h2>
        <select aria-label={t('Request history')} bind:value={minutes}>
          {#each [5,15,60] as n (n)}<option value={n}>{t('Last ')}{n}{t(' min')}</option>{/each}
        </select>
      </header>
      {#if values.length}
        <p>{t('Peak ')}{number.format(peak)}{t(' / min · Live samples since opening this page')}</p>
        <svg viewBox="-48 0 655 160" role="img" aria-label={t('Live MCP request rate')}>
          {#each [8,43,78,113,148] as y (y)}
            <path d={'M0 '+y+'H600'} stroke="var(--border)" />
          {/each}
          <text x="-24" y="14">{number.format(Math.max(1,peak))}</text>
          <text x="-24" y="152">0</text>
          {#each segments as segment (segment)}
            {@const line = segment.map(p => p.x + ',' + p.y).join(' ')}
            <polygon points={segment[0].x+',148 '+line+' '+segment[segment.length-1].x+',148'} opacity=".1" />
            <polyline points={line} stroke="currentColor" stroke-width="3" fill="none" />
            {#each segment as point (point)}
              <circle cx={point.x} cy={point.y} r={points.length > 50 ? 1 : 4} />
            {/each}
          {/each}
        </svg>
        <footer><span>{Math.round(span/1000)}{t(' seconds ago')}</span><span>{t('Now')}</span></footer>
      {:else}
        <EmptyState title={none} description={t('Waiting for two consecutive MCP counter readings.')} />
      {/if}
    </section>
    <section>
      <h2>{t('Services')}</h2>
      {#each sample?.nodes ?? [] as node,i (bases[i])}
        <div class="service">
          <header><span class="role">{node.role}</span><b>{node.id}</b><Badge tone={node.status === 'Healthy' ? 'ok' : node.status === 'Unavailable' ? 'danger' : 'warn'}>{t(node.status)}</Badge></header>
          {#if node.version != null}<small>{t('Schema v')}{node.version}</small>{/if}
          {#if node.requests != null}<p>{node.requests}{t(' MCP requests')}{node.inFlight != null ? ' · '+ node.inFlight + t(' in flight') : ''}</p>{/if}
          {#if node.connections != null}<small>{node.connections}{t(' DB connections')}{node.idle != null ? ' · '+ node.idle + t(' idle') : ''}</small>{/if}
          {#if node.issues.length}<Alert tone="warn">{node.issues.map(t).join(' · ')}</Alert>{/if}
        </div>
      {/each}
    </section>
    <section>
      <h2>{t('Agent runs · last 7 days')}</h2>
      {#if days && total}
        <p>{total}{t(' change sets proposed by agents · UTC')}</p>
        <svg viewBox="0 0 560 184" role="img" aria-label={t('Agent runs by day') + ' ' + days.map(d => weekday.format(new Date(d.date)) + ' ' + d.count).join(', ')}>
          {#each days as day,i (day.date)}
            {@const height = day.count/highest*120}
            <g transform={'translate('+(40+i*80)+' 0)'}>
              <rect x="-20" y="30" width="40" height="120" rx="6" opacity=".08" />
              <rect x="-20" y={150-height} width="40" {height} rx="6"/>
              <text y={142-height}>{day.count}</text>
              <text y="177">{weekday.format(new Date(day.date))}</text>
            </g>
          {/each}
        </svg>
      {:else}
        <EmptyState title={none} description={t('Agent proposals appear here for the last seven UTC days.')} />
      {/if}
    </section>
    <section>
      <h2>{t('Top MCP tools by calls')}</h2>
      <p>{t('Latest 100 capability calls · 24h')}</p>
      {#if calls?.total}
        {#each calls.top as [name,count], i (name)}
          <div class="tool"><span>{i+1}</span><code>{name}</code><b>{count}</b></div>
        {/each}
      {:else}
        <EmptyState title={none} description={t('Audited MCP calls populate rankings, latency and error rate.')} />
      {/if}
    </section>
  </div>
  <nav aria-label="Developer shortcuts">
    <a href="/agents">Agent settings</a><a href="/developer/mcp">MCP connections</a><a href="/developer/evals">Evaluation reports</a>
  </nav>
{/if}

<style>
  .overview, .tiles { display:grid; gap:var(--space-4); grid-template-columns:minmax(0, 1.65fr) minmax(0,1fr); }
  .overview { padding:var(--space-3); margin:0 calc(-1 * var(--space-3)); border-radius:1.5rem; background:light-dark(#f5f6fa,var(--bg)); --chart:light-dark(#4f46e5,#ada7ff); font-variant-numeric:tabular-nums; container-type:inline-size; }
  .tiles { grid-column:1/-1; grid-template-columns:repeat(4,minmax(0,1fr)); }
  section { background:var(--surface); padding:clamp(1rem,2cqi,1.5rem); border-radius:1.5rem; box-shadow:0 3px 16px color-mix(in srgb,var(--chart) 7%,transparent); border:1px solid color-mix(in srgb,var(--chart) 8%,transparent); overflow-wrap:anywhere; }
  header, footer, .tool { display:flex; align-items:center; justify-content:space-between; gap:.5rem; flex-wrap:wrap; }
  h2 { font-size:1rem; margin:0; }
  .tiles h2, small, p, footer { color:var(--text-muted); font-size:var(--text-sm); }
  strong { display:block; margin:.5rem 0; font-size:var(--text-xl); }
  strong.empty { font-size:var(--text-lg); }
  select { font-size:var(--text-sm); width:auto; }
  p { margin:.5rem 0; }
  .service, .tool { margin-top:1rem; padding-top:1rem; border-top:1px solid var(--border); }
  .role, .tool span { color:var(--chart); background:color-mix(in srgb,var(--chart) 12%,transparent); border-radius:2rem; font-size:var(--text-sm); padding:.35rem .6rem; font-weight:700; }
  .service b { flex:1; }
  .service header { margin-bottom:.5rem; }
  code { flex:1; min-width:0; }
  svg { display:block; width:100%; color:var(--chart); fill:currentColor; overflow:visible; margin:1rem 0 .5rem; }
  text { fill:var(--text); text-anchor:middle; font-size:16px; }
  @container (max-width: 48rem) {
    .tiles { grid-template-columns:repeat(2,minmax(0,1fr)); }
    .overview > section { grid-column:1/-1; }
  }
nav {display:flex;gap:10px;flex-wrap:wrap;margin-block:20px}
nav a {background:var(--surface);color:var(--accent);border-radius:24px;padding:9px 15px;text-decoration:none;font-weight:600}
.overview section {border:1px solid var(--border-soft);border-radius:20px;box-shadow:var(--shadow);padding:22px}
.tiles section:first-child {background:linear-gradient(125deg,var(--surface),var(--selected))}
.tiles section strong:not(.empty) {color:var(--accent);letter-spacing:-.04em}
.pulse {color:#fff;background:#020307;position:relative;overflow:hidden;isolation:isolate;border-radius:24px;padding:32px;margin-bottom:18px}
.pulse strong{display:block;font-size:42px;margin:12px 0;letter-spacing:-.04em}
.pulse div{position:absolute;right:0;top:-35%;width:45%;height:170%;z-index:-1}
@media(max-width:700px){.pulse div{opacity:.4}}
</style>
