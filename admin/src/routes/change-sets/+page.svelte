<script lang="ts">
  import Dialog from '#lib/components/kit/Dialog.svelte';
  let preview=$state<ChangeSet|null>(null);
  import { followReviews } from '#lib/api/events.ts';
  import PageHeader from '#lib/components/kit/PageHeader.svelte';
  import Alert from '#lib/components/kit/Alert.svelte';
  import { onMount } from 'svelte';
  import { api, describeError, type ChangeSet, type ChangeSetFilter, type ChangeSetStatus, type PlanClass } from '#lib/api/index.ts';
  import ClassBadge from '#lib/components/ClassBadge.svelte';
  import StatusTag from '#lib/components/StatusTag.svelte';
  import { authorLabel, headlineOf } from '#lib/changesets/summary.ts';
  import { formatTimestamp } from '#lib/datetime.ts';
  import { auth } from '#lib/stores/auth.svelte.ts';

  const STATUSES: Array<{ value: ChangeSetStatus; label: string }> = [
    { value: 'proposed', label: 'Waiting for approval' },
    { value: 'applied', label: 'Applied' },
    { value: 'rejected', label: 'Rejected or refused' },
    { value: 'undone', label: 'Undone' },
    { value: 'failed', label: 'Failed' }
  ];
  const RISKS: PlanClass[] = ['instant', 'rewrite', 'destructive', 'code'];

  let rows = $state<ChangeSet[]>([]);
  let loading = $state(true);
  let error = $state<string | null>(null);
  let status = $state<ChangeSetStatus | ''>('');
  let risk = $state<PlanClass | ''>('');
  let author = $state('');
  let agent = $state('');

  /** Everyone and every agent seen so far, for the filter menus (approvers cannot list users). */
  let people = $state<Record<string, string>>({});
  let agents = $state<Record<string, string>>({});

  const filter = $derived<ChangeSetFilter>({
    ...(status ? { status } : {}),
    ...(risk ? { risk } : {}),
    ...(author ? { author } : {}),
    ...(agent ? { agent } : {}),
    limit: 100
  });
  const filtered = $derived(Boolean(status || risk || author || agent));
  /** A reviewer sees every change set; everyone else only their own and their agents'. */
  const seesAll = $derived(auth.isAdmin || (auth.user?.approve_change_sets ?? 'none') !== 'none');

  function remember(list: ChangeSet[]) {
    const p = { ...people };
    const a = { ...agents };
    for (const s of list) {
      if (s.author.kind === 'agent') {
        a[s.author.id] = s.author_name ?? s.author.id.slice(0, 8);
        if (s.author.on_behalf_of) p[s.author.on_behalf_of] = s.on_behalf_of_name ?? s.author.on_behalf_of.slice(0, 8);
      } else {
        p[s.author.id] = s.author_name ?? s.author.id.slice(0, 8);
      }
    }
    people = p;
    agents = a;
  }

  let seq = 0;
  async function load(quiet = false) {
    const mine = ++seq;
    if (!quiet) loading = true;
    try {
      const list = await api.listChangeSets(filter);
      if (mine !== seq) return;
      rows = list;
      remember(list);
      error = null;
    } catch (e) {
      if (mine !== seq) return;
      error = describeError(e);
    } finally {
      if (mine === seq) loading = false;
    }
  }

  // Reload when a filter changes.
  $effect(() => {
    void filter;
    void load();
  });

  onMount(() => {
    return followReviews(() => load(true));
  });

  function clear() {
    status = '';
    risk = '';
    author = '';
    agent = '';
  }
</script>

<svelte:head>
  <title>Change sets · Contentera admin</title>
</svelte:head>

{#if preview}<Dialog open title={preview.title} onclose={()=>preview=null}>
 <ClassBadge cls={preview.risk}/> <StatusTag set={preview}/>
 <p>{headlineOf(preview)}</p>
 <p class="muted">{authorLabel(preview)} · {formatTimestamp(preview.created_at)}</p>
 <a class="button primary" href="/change-sets/{preview.id}">Review all changes</a>
</Dialog>{/if}
<PageHeader title="Reviews" description="Review proposed changes before they take effect.">
  {#snippet actions()}
    <button type="button" onclick={() => load()} data-testid="refresh">Refresh</button>
  {/snippet}
</PageHeader>
<p class="muted lead">
  Every change to the data model that an agent or a person proposes is a <strong>change set</strong>: it is reviewed first and applied
  only when someone allowed to approve it says yes.
  {#if seesAll}You see all of them.{:else}You see the ones you or your agents proposed.{/if}
</p>

<div class="queue" role="group" aria-label="Review queue">
    {#each [{value:'',label:'All'},...STATUSES.slice(0,3)] as choice (choice.value)}
      <button aria-pressed={status===choice.value} onclick={()=>status=choice.value as ChangeSetStatus|''}>{choice.label}</button>
    {/each}
  </div>
<form class="filters" onsubmit={(e) => e.preventDefault()} aria-label="Filter change sets" data-testid="filters">
  <div class="field">
    <label for="f-status">Status</label>
    <select id="f-status" bind:value={status}>
      <option value="">Any status</option>
      {#each STATUSES as s (s.value)}<option value={s.value}>{s.label}</option>{/each}
    </select>
  </div>
  <div class="field">
    <label for="f-risk">Risk</label>
    <select id="f-risk" bind:value={risk}>
      <option value="">Any risk</option>
      {#each RISKS as r (r)}<option value={r}>{r}</option>{/each}
    </select>
  </div>
  <div class="field">
    <label for="f-author">Asked by</label>
    <select id="f-author" bind:value={author}>
      <option value="">Anyone</option>
      {#each Object.entries(people) as [id, name] (id)}<option value={id}>{name}</option>{/each}
    </select>
  </div>
  <div class="field">
    <label for="f-agent">Agent</label>
    <select id="f-agent" bind:value={agent}>
      <option value="">Any agent</option>
      {#each Object.entries(agents) as [id, name] (id)}<option value={id}>{name}</option>{/each}
    </select>
  </div>
  {#if filtered}<button type="button" onclick={clear} data-testid="clear-filters">Clear filters</button>{/if}
</form>

{#if error}
  <Alert tone="danger" testid="list-error">
    <p>Cannot load the change sets: {error}</p>
    <button type="button" onclick={() => load()}>Try again</button>
  </Alert>
{:else if loading}
  <p class="muted" role="status">Loading change sets…</p>
{:else}
  <div class="table-wrap">
    <table class="data" data-testid="change-set-table">
      <caption class="visually-hidden">Change sets{filtered ? ' (filtered)' : ''}</caption>
      <thead>
        <tr><th>Change</th><th>Risk</th><th>Status</th><th>Asked by</th><th>Proposed</th></tr>
      </thead>
      <tbody>
        {#each rows as s (s.id)}
          <tr data-testid="change-set-row" data-status={s.status}>
            <td>
              <a href="/change-sets/{s.id}" data-testid="change-set-link"><strong>{s.title}</strong></a>
              <div class="muted headline">{headlineOf(s)}</div>
            </td>
            <td><ClassBadge cls={s.risk} /></td>
            <td><StatusTag set={s} /> <button class="link" onclick={()=>preview=s}>Quick review</button></td>
            <td>{authorLabel(s)}</td>
            <td>{formatTimestamp(s.created_at)}</td>
          </tr>
        {:else}
          <tr>
            <td colspan="5" class="empty" data-testid="list-empty">
              {filtered ? 'No change sets match these filters.' : 'No change sets yet. When an agent or a person proposes a change, it appears here.'}
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
{/if}

<style>
  .lead {
    margin-top: 0;
    max-width: 52rem;
  }
  .filters {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-3);
    align-items: end;
    margin-bottom: var(--space-4);
  }
  .field {
    display: grid;
    gap: var(--space-1);
  }
  .headline {
    font-size: var(--text-sm);
  }
.queue {display:flex;gap:6px;flex-wrap:wrap;margin:18px 0}
.queue button {border:0;border-radius:24px;background:var(--surface)}
.queue button[aria-pressed=true] {background:var(--primary-blue);color:white}
.filters {background:var(--surface);padding:18px;border-radius:18px;border:1px solid var(--border-soft)}
.table-wrap {border-radius:18px;box-shadow:var(--shadow)}
table.data td {padding-block:18px}
td a {color:var(--text);text-decoration:none}
td a:hover {color:var(--accent)}
tr[data-status=proposed] td:first-child {border-left:4px solid var(--accent)}
</style>
