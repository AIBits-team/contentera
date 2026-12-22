<script lang="ts">
  import { untrack } from 'svelte';
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import { describeError } from '#lib/api/errors.ts';
  import { saveHandoff } from '#lib/agent/handoff.ts';
  import AdminOnly from '#lib/components/AdminOnly.svelte';
  import { Alert, Badge, Button, PageHeader, Spinner } from '#lib/components/kit/index.ts';
  import Segmented from '#lib/components/monitoring/Segmented.svelte';
  import { poll } from '#lib/components/monitoring/poll.ts';
  import {
    KINDS, LEVELS, RANGES, activityText, explain, getActivity, getLogs, headline, phases, roleName, show,
    type Activity, type Level, type LogLine, type LogPage, type RangeName
  } from '#lib/monitoring.ts';
  import { auth } from '#lib/stores/auth.svelte.ts';

  type Kind = 'service' | 'activity';
  const SECS: Record<RangeName, number> = { '1h': 3600, '24h': 86_400, '7d': 604_800 };
  const TONES = { error: 'danger', warn: 'warn', info: 'neutral' } as const;
  const SERVICES = ['all', 'api', 'worker', 'scheduler', 'agent', 'omni', 'mcp'];
  const FULL = 50;

  const asked = untrack(() => page.url.searchParams);
  const askedLevels = asked.get('level')?.split(',') ?? [];

  let kind = $state<Kind>('service');
  let range = $state<RangeName>('24h');
  let text = $state(asked.get('q') ?? '');
  let q = $state(asked.get('q') ?? '');
  let trace = $state(asked.get('trace') ?? '');
  let service = $state('');
  let who = $state('');
  let levels = $state<Level[]>(LEVELS.map((l) => l.id).filter((l) => !askedLevels.length || askedLevels.includes(l)));
  let live = $state(true);
  let lines = $state.raw<LogLine[]>();
  let volume = $state.raw<LogPage['meta']['volume']>();
  let changes = $state.raw<Activity[]>();
  let stored = $state(true);
  let more = $state(false);
  let extra = $state(false);
  let failed = $state('');
  let loading = $state(false);
  let openId = $state<number | null>(null);

  const stamp = new Intl.DateTimeFormat('en-GB', { hour: '2-digit', minute: '2-digit', second: '2-digit' });
  const full = new Intl.DateTimeFormat('en-GB', { dateStyle: 'medium', timeStyle: 'medium' });
  const day = new Intl.DateTimeFormat('en-GB', { day: 'numeric', month: 'short' });
  const today = (at: string) => new Date(at).toDateString() === new Date().toDateString();
  const time = (at: string) => (today(at) ? '' : `${day.format(new Date(at))} `) + stamp.format(new Date(at));

  // Typing waits a moment before it searches.
  $effect(() => {
    const next = text.trim();
    const timer = setTimeout(() => (q = next), 300);
    return () => clearTimeout(timer);
  });

  function logQuery(): Record<string, string> {
    const out: Record<string, string> = {
      since: new Date(Date.now() - SECS[range] * 1000).toISOString(),
      level: levels.join(','),
      limit: String(FULL)
    };
    if (q) out.q = q;
    if (service) out.service = service;
    if (trace) out.trace = trace;
    return out;
  }
  function activityQuery(): Record<string, string> {
    return {
      since: new Date(Date.now() - SECS[range] * 1000).toISOString(),
      limit: String(FULL),
      ...(who ? { actor_kind: who } : {})
    };
  }

  async function load(signal?: AbortSignal) {
    loading = true;
    try {
      if (kind === 'activity') {
        const got = await getActivity(activityQuery());
        if (signal?.aborted) return;
        changes = got.data;
        more = got.data.length === FULL;
      } else if (levels.length === 0) {
        lines = [];
        volume = undefined;
        more = false;
      } else {
        const got = await getLogs(logQuery());
        if (signal?.aborted) return;
        lines = got.data;
        volume = got.meta.volume;
        stored = got.meta.stored;
        more = got.meta.more;
      }
      extra = false;
      failed = '';
    } catch (e) {
      if (!signal?.aborted) failed = describeError(e);
    } finally {
      if (!signal?.aborted) loading = false;
    }
  }

  $effect(() => {
    // What the list depends on; the calls themselves read it later.
    void [kind, range, q, trace, service, who, levels.join()];
    if (!auth.isAdmin) return;
    const following = live;
    if (following) return poll(load, 5_000);
    const controller = new AbortController();
    void untrack(() => load(controller.signal));
    return () => controller.abort();
  });

  async function older() {
    live = false;
    loading = true;
    try {
      if (kind === 'activity') {
        const got = await getActivity({ ...activityQuery(), offset: String(changes?.length ?? 0) });
        changes = [...(changes ?? []), ...got.data];
        more = got.data.length === FULL;
      } else {
        const got = await getLogs({ ...logQuery(), before: String(lines?.at(-1)?.id ?? 0) });
        lines = [...(lines ?? []), ...got.data];
        more = got.meta.more;
      }
      extra = true;
    } catch (e) {
      failed = describeError(e);
    } finally {
      loading = false;
    }
  }

  const counts = $derived(
    Object.fromEntries(LEVELS.map((l) => [l.id, volume?.bars.reduce((n, b) => n + b[l.id], 0) ?? 0])) as Record<Level, number>
  );
  const total = $derived(counts.error + counts.warn + counts.info);
  const highest = $derived(Math.max(1, ...(volume?.bars.map((b) => b.error + b.warn + b.info) ?? [])));
  const line = $derived(kind === 'service' ? lines?.find((l) => l.id === openId) : undefined);
  const done = $derived(kind === 'activity' ? changes?.find((a) => a.id === openId) : undefined);
  const parts = $derived(line ? phases(line) : []);
  const fields = $derived.by((): [string, string][] => {
    if (line) {
      const known: [string, string][] = [
        ['Time', full.format(new Date(line.at))],
        ['Service', roleName(line.service)],
        ['Node', line.node_id],
        ['Source', line.target]
      ];
      if (line.trace_id) known.push(['Trace', line.trace_id]);
      const rest = Object.entries(line.fields).filter(([k]) => k !== 'phases');
      return known.concat(rest.map(([k, v]) => [k, typeof v === 'object' ? JSON.stringify(v) : String(v)]));
    }
    if (done) {
      const known: [string, string][] = [
        ['Time', full.format(new Date(done.at))],
        ['Who', `${KINDS[done.actor.kind] ?? done.actor.kind} ${done.actor.id}`],
        ['Action', done.action]
      ];
      if (done.collection) known.push(['Collection', done.collection]);
      if (done.item) known.push(['Item', done.item]);
      return known;
    }
    return [];
  });
  const label = (i: number) => {
    if (!volume) return '';
    const at = new Date(Date.parse(volume.since) + i * volume.step_secs * 1000);
    return at.toLocaleString('en-GB', { ...(range === '7d' ? { weekday: 'short' } : {}), hour: '2-digit', minute: '2-digit' });
  };

  function toggle(l: Level) {
    levels = LEVELS.map((x) => x.id).filter((x) => (x === l ? !levels.includes(x) : levels.includes(x)));
  }
  function pick(k: Kind) {
    kind = k;
    openId = null;
    more = false;
  }
  function follow(id: string) {
    trace = id;
    text = q = '';
    service = '';
    levels = LEVELS.map((l) => l.id);
  }
  function ask(l: LogLine) {
    saveHandoff(`Our server logged this ${l.level} at ${full.format(new Date(l.at))} on ${roleName(l.service)}: "${headline(l)}". ${explain(l)} What could cause it and what should I check?`);
    void goto('/agent');
  }
  function download() {
    const rows = kind === 'activity' ? changes : lines;
    const url = URL.createObjectURL(new Blob([JSON.stringify(rows, null, 2)], { type: 'application/json' }));
    const a = document.createElement('a');
    a.href = url;
    a.download = `contentera-${kind === 'activity' ? 'activity' : 'logs'}-${new Date().toISOString().slice(0, 19).replaceAll(':', '')}.json`;
    a.click();
    URL.revokeObjectURL(url);
  }
</script>

<svelte:head><title>Logs · Contentera</title></svelte:head>
<AdminOnly>
  <PageHeader title="Logs">
    {#snippet actions()}
      <Button aria-pressed={live} onclick={() => (live = !live)}><i class="live" class:on={live}></i>{live ? 'Live' : 'Paused'}</Button>
      <Button disabled={!(kind === 'activity' ? changes : lines)?.length} onclick={download}>Download</Button>
    {/snippet}
  </PageHeader>
  <div class="stack">
    <div class="filters">
      <Segmented label="Kind of log" options={[{ id: 'service', label: 'Service logs' }, { id: 'activity', label: 'Who did what' }]} value={kind} onpick={pick} />
      <Segmented label="Period" options={RANGES} value={range} onpick={(r) => (range = r)} />
      {#if kind === 'service'}
        <input type="search" aria-label="Search the log" placeholder="Search messages, addresses, codes" bind:value={text} />
        <select aria-label="Service" bind:value={service}>
          <option value="">All services</option>
          {#each SERVICES as s (s)}<option value={s}>{roleName(s)}</option>{/each}
        </select>
      {:else}
        <select aria-label="Who" bind:value={who}>
          <option value="">Everyone</option>
          {#each Object.entries(KINDS) as [k, name] (k)}<option value={k}>{name}</option>{/each}
        </select>
      {/if}
    </div>
    {#if failed}<Alert tone="danger">Could not read the log: {failed}</Alert>{/if}
    {#if kind === 'service' && !stored}<Alert tone="warn">Monitoring is turned off on this server, so new lines are not stored.</Alert>{/if}

    {#if kind === 'service'}
      <section class="panel">
        <div class="head">
          <h2>{total.toLocaleString('en')} {total === 1 ? 'line' : 'lines'}</h2>
          <div class="levels" role="group" aria-label="Levels">
            {#each LEVELS as l (l.id)}
              <button type="button" aria-pressed={levels.includes(l.id)} onclick={() => toggle(l.id)}>
                <i style:background="var(--chart-{l.id})"></i>{l.label}
                {#if levels.includes(l.id)}<b>{counts[l.id].toLocaleString('en')}</b>{/if}
              </button>
            {/each}
          </div>
        </div>
        {#if volume}
          <div class="bars" role="img" aria-label="Lines over time: {counts.error} errors, {counts.warn} warnings, {counts.info} info">
            {#each volume.bars as b, i (i)}
              <div class="bar" title="{label(i)}: {b.error} errors, {b.warn} warnings, {b.info} info">
                {#each LEVELS as l (l.id)}
                  {#if b[l.id]}<span style:height="{Math.max(3, (b[l.id] / highest) * 100)}%" style:background="var(--chart-{l.id})"></span>{/if}
                {/each}
              </div>
            {/each}
          </div>
          <div class="times" aria-hidden="true">{#each [0, 12, 24, 36, 48] as i (i)}<span>{label(i)}</span>{/each}</div>
        {/if}
      </section>
      {#if trace}
        <div class="trace"><span>Only the request <code>{trace}</code></span><Button size="sm" onclick={() => (trace = '')}>Show all lines</Button></div>
      {/if}
    {/if}

    <div class="split" class:open={line || done}>
      <section class="panel list" aria-busy={loading} data-testid="log-list">
        {#if kind === 'service'}
          {#each lines ?? [] as l (l.id)}
            <button type="button" class="entry" aria-pressed={l.id === openId} onclick={() => (openId = l.id === openId ? null : l.id)}>
              <time datetime={l.at}>{time(l.at)}</time>
              <span class="level"><Badge tone={TONES[l.level]}>{LEVELS.find((x) => x.id === l.level)?.label}</Badge></span>
              <span class="what"><b>{headline(l)}</b><small>{roleName(l.service)} · {l.node_id}</small></span>
            </button>
          {/each}
        {:else}
          {#each changes ?? [] as a (a.id)}
            <button type="button" class="entry" aria-pressed={a.id === openId} onclick={() => (openId = a.id === openId ? null : a.id)}>
              <time datetime={a.at}>{time(a.at)}</time>
              <span class="level"><Badge tone={a.actor.kind === 'agent' ? 'info' : 'neutral'}>{KINDS[a.actor.kind] ?? a.actor.kind}</Badge></span>
              <span class="what"><b>{activityText(a)}</b><small>{a.action}</small></span>
            </button>
          {/each}
        {/if}
        {#if (kind === 'service' ? lines : changes)?.length === 0}
          <p class="muted nothing">Nothing matches. Try a longer period{kind === 'service' ? ', clear the search or turn a level back on' : ''}.</p>
        {:else if !(kind === 'service' ? lines : changes)}
          {#if !failed}<Spinner label="Loading the log" />{/if}
        {:else}
          <div class="foot">
            <small>Showing {(kind === 'service' ? lines : changes)?.length}{kind === 'service' && total ? ` of ${total.toLocaleString('en')}` : ''}{extra ? '. Live is paused while you read older lines' : ''}</small>
            {#if more}<Button size="sm" busy={loading && !live} onclick={older}>Show older</Button>{/if}
          </div>
        {/if}
      </section>

      {#if line || done}
        <aside class="panel detail" aria-label="Details" data-testid="log-detail">
          <div class="head">
            <h2>{line ? headline(line) : done ? activityText(done) : ''}</h2>
            <Button size="sm" onclick={() => (openId = null)}>Close</Button>
          </div>
          {#if line && explain(line)}<p class="muted">{explain(line)}</p>{/if}
          <dl>{#each fields as [k, v] (k)}<dt>{k}</dt><dd>{v}</dd>{/each}</dl>
          {#if parts.length}
            <div>
              <h3>Where the time went</h3>
              {#each parts as p (p.name)}
                <div class="part"><span>{p.name}</span><strong>{show(p.ms, 'ms')}</strong></div>
                <div class="track"><span style:margin-left="{Math.min(p.start, 98.5)}%" style:width="{Math.max(1.5, p.share)}%"></span></div>
              {/each}
            </div>
          {/if}
          <div class="actions">
            {#if line}
              <Button variant="primary" onclick={() => ask(line)}>Ask the assistant</Button>
              {#if line.trace_id && line.trace_id !== trace}<Button onclick={() => follow(line.trace_id ?? '')}>Show this request</Button>{/if}
            {:else if done?.change_set_id}
              <Button variant="primary" href="/change-sets/{done.change_set_id}">Open the change</Button>
            {/if}
          </div>
        </aside>
      {/if}
    </div>
  </div>
</AdminOnly>

<style>
  .stack { display:grid; gap:20px; font-variant-numeric:tabular-nums; }
  .stack > * { min-width:0; }
  .live { display:inline-block; width:8px; height:8px; border-radius:50%; margin-right:8px; background:var(--chart-quiet); }
  .live.on { background:var(--ok); }
  .filters { display:flex; flex-wrap:wrap; align-items:center; gap:12px; }
  .filters input { flex:1 1 14rem; min-height:44px; border-radius:var(--radius-pill); padding-inline:18px; }
  .filters select { min-height:44px; border-radius:var(--radius-pill); }
  .panel { background:var(--surface); border-radius:var(--radius-card); box-shadow:var(--shadow); padding:24px; }
  .panel h2 { margin:0; font-size:var(--text-lg); overflow-wrap:anywhere; }
  .head { display:flex; flex-wrap:wrap; justify-content:space-between; align-items:center; gap:8px 20px; margin-bottom:14px; }
  .levels { display:flex; flex-wrap:wrap; gap:8px; }
  .levels button { display:inline-flex; align-items:center; gap:8px; min-height:36px; border:1px solid var(--border-soft); border-radius:var(--radius-pill); background:transparent; color:var(--text-muted); font-size:var(--text-sm); padding:0 14px; }
  .levels button[aria-pressed='true'] { background:var(--surface-2); color:var(--text); }
  .levels i { width:10px; height:10px; border-radius:3px; }
  .levels button[aria-pressed='false'] i { opacity:.35; }
  .bars { display:flex; align-items:flex-end; gap:2px; height:92px; border-bottom:1px solid var(--border); }
  .bar { flex:1; height:100%; display:flex; flex-direction:column; justify-content:flex-end; align-items:center; gap:1px; }
  .bar span { width:100%; max-width:24px; flex:none; }
  .bar span:first-child { border-radius:3px 3px 0 0; }
  .times { display:flex; justify-content:space-between; margin-top:8px; font-size:.75rem; color:var(--text-muted); }
  .trace { display:flex; flex-wrap:wrap; align-items:center; gap:12px; overflow-wrap:anywhere; }
  .split { display:grid; grid-template-columns:minmax(0,1fr); gap:20px; align-items:start; }
  .split.open { grid-template-columns:minmax(0,1.65fr) minmax(0,1fr); }
  .list { padding:12px; }
  .entry { width:100%; min-height:58px; height:auto; display:flex; align-items:center; gap:14px; padding:10px 12px; border:0; border-bottom:1px solid var(--border-soft); border-radius:0; background:transparent; color:var(--text); text-align:left; white-space:normal; }
  .entry:hover { background:var(--surface-warm); }
  .entry[aria-pressed='true'] { background:var(--selected); border-radius:12px; border-color:transparent; }
  .entry time { flex:none; font:var(--text-sm) var(--font-mono); color:var(--text-muted); }
  .entry[aria-pressed='true'] :is(time, small) { color:var(--text-2); }
  .entry .level { flex:0 0 5.25rem; }
  .what { flex:1; min-width:0; }
  .what b { display:block; font-weight:500; overflow-wrap:anywhere; }
  small { font-size:var(--text-sm); color:var(--text-muted); font-weight:400; }
  .nothing { text-align:center; padding:28px 0; margin:0; }
  .foot { display:flex; justify-content:space-between; align-items:center; gap:12px; padding:14px 12px 6px; }
  .detail { display:grid; gap:16px; position:sticky; top:16px; }
  .detail > * { min-width:0; }
  .detail .head { margin:0; flex-wrap:nowrap; align-items:flex-start; }
  .detail p { margin:0; }
  .detail h3 { margin:0 0 10px; }
  dl { display:grid; grid-template-columns:auto minmax(0,1fr); gap:8px 18px; margin:0; font-size:.875rem; }
  dt { color:var(--text-muted); }
  dd { margin:0; font:var(--text-sm) var(--font-mono); overflow-wrap:anywhere; }
  .part { display:flex; justify-content:space-between; font-size:var(--text-sm); margin-top:8px; }
  .track { height:8px; margin-top:3px; border-radius:4px; background:var(--surface-2); overflow:hidden; }
  .track span { display:block; height:8px; border-radius:4px; background:var(--chart-1); }
  .actions { display:flex; flex-wrap:wrap; gap:10px; }
  @media (max-width:1000px) { .split.open { grid-template-columns:minmax(0,1fr); } .detail { order:-1; position:static; } }
  @media (max-width:700px) { .panel { padding:18px; } .list { padding:8px; } .entry { flex-wrap:wrap; gap:6px 10px; } .what { flex-basis:100%; } .times span:nth-child(even) { display:none; } }
</style>
