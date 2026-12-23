<script lang="ts">
  import { displayNameOf, generatedName } from '#lib/collection-name.ts';
  import Icon from '#lib/components/Icon.svelte';
  import { plain } from '#lib/studio/content.ts';
  import ArticlePreview from '#lib/components/ArticlePreview.svelte';
  import PageHeader from '#lib/components/kit/PageHeader.svelte';
  import Alert from '#lib/components/kit/Alert.svelte';
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import { untrack } from 'svelte';
  import { ApiError, api, describeError, type Item } from '#lib/api/index.ts';
  import ConfirmDialog from '#lib/components/ConfirmDialog.svelte';
  import FilterBuilder, { type FilterState } from '#lib/components/FilterBuilder.svelte';
  import Pagination from '#lib/components/Pagination.svelte';
  import { filterFields, isEmptyFilter, searchableFields } from '#lib/filter/filter.ts';
  import { formatCell } from '#lib/items/format.ts';
  import {
    PAGE_SIZES,
    STATUS_FILTERS,
    parseDays,
    parseSort,
    formatSort,
    allColumns,
    buildListOptions,
    clampPage,
    listQueryToParams,
    nextSort,
    orderColumns,
    pageCount,
    parseListQuery,
    rangeLabel,
    sanitizeColumns,
    sortDirection,
    defaultColumns,
    type ListQuery
  } from '#lib/items/list-state.ts';
  import { live } from '#lib/stores/live.svelte.ts';

  const name = $derived(page.params.collection ?? '');
  const collection = $derived(live.schema?.collections.find((c) => c.name === name));
  /** Changes only when the fields really change (the schema object is replaced on every poll). */
  const schemaKey = $derived(collection ? collection.fields.map((f) => `${f.name}:${f.type}`).join(',') : '');
  const query = $derived(parseListQuery(page.url.searchParams));
  const hasWorkflow = $derived(collection?.workflow === 'draft_publish');
  const statusActive = $derived(hasWorkflow && query.status !== null);
  const columnDefs = $derived(allColumns(collection));
  const typeOf = $derived(new Map(columnDefs.map((c) => [c.name, c.type])));
  const fields = $derived(filterFields(collection));

  /* ---- columns (persisted per collection) ---- */
  let chosen = $state<string[]>([]);
  let chosenFor = '';
  $effect(() => {
    if (!collection || chosenFor === `${name}|${schemaKey}`) return;
    chosenFor = `${name}|${schemaKey}`;
    let saved: unknown = null;
    try {
      saved = JSON.parse(localStorage.getItem(`contentera.columns.${name}`) ?? 'null');
    } catch {
      /* corrupt or unavailable: use defaults */
    }
    chosen = sanitizeColumns(saved, collection);
  });

  function setColumns(next: string[]) {
    chosen = next;
    try {
      localStorage.setItem(`contentera.columns.${name}`, JSON.stringify(next));
    } catch {
      /* not persisted */
    }
  }

  function toggleColumn(col: string, on: boolean) {
    const next = on ? [...chosen, col] : chosen.filter((c) => c !== col);
    if (next.length === 0) return; // keep at least one column
    setColumns(orderColumns(next, collection));
  }

  /* ---- data ---- */
  let rows = $state<Item[]>([]);
  let total = $state<number | null>(null);
  let loading = $state(false);
  let error = $state<string | null>(null);
  let forbidden = $state(false);
  /** `columns`: ask for the chosen fields; `all`: ask for `*` (a role with a field allow-list). */
  let fieldMode = $state<'columns' | 'all'>('columns');
  /** Text fields the server refused to search because the role may not read them (learned from 403 `details.field`). */
  let unreadable: string[] = [];
  let seq = 0;

  const shownColumns = $derived.by(() => {
    const ordered = orderColumns(chosen, collection);
    if (fieldMode === 'all' && rows.length > 0) return ordered.filter((c) => c in rows[0]);
    return ordered;
  });
  const hiddenByRole = $derived(fieldMode === 'all' && orderColumns(chosen, collection).length > shownColumns.length);

  async function load() {
    if (!collection) return;
    const mine = ++seq;
    loading = true;
    error = null;
    forbidden = false;
    const q = untrack(() => query);
    const cols = untrack(() => chosen);
    try {
      let result;
      // A role with a field allow-list gets 403 field_not_allowed (details.field) for anything it may not read:
      // first the chosen columns (-> ask for `*`), then the text fields the search filters on (-> leave them out).
      for (let attempt = 0; ; attempt++) {
        try {
          result = await api.listItems(
            name,
            buildListOptions(q, collection, fieldMode === 'columns' ? orderColumns(cols, collection) : null, unreadable)
          );
          break;
        } catch (e) {
          if (!(e instanceof ApiError) || e.code !== 'field_not_allowed' || attempt > 30) throw e;
          const field = (e.details as { field?: unknown } | undefined)?.field;
          if (fieldMode === 'columns' && (typeof field !== 'string' || cols.includes(field))) {
            fieldMode = 'all';
          } else if (q.q.trim() && typeof field === 'string' && searchableFields(collection).includes(field) && !unreadable.includes(field)) {
            unreadable = [...unreadable, field];
            if (searchableFields(collection).every((f) => unreadable.includes(f))) {
              throw new Error('Search is not available: your role may not read any text field of this collection.', { cause: e });
            }
          } else throw e;
        }
      }
      if (mine !== seq) return;
      rows = result.data;
      total = result.total;
      selected = [];
      // A page past the end (after deleting, or a stale link): go to the last one.
      if (result.total !== null && result.data.length === 0 && q.page > 1) {
        void go({ page: clampPage(q.page, result.total, q.size) });
      }
    } catch (e) {
      if (mine !== seq) return;
      rows = [];
      total = null;
      if (e instanceof ApiError && (e.status === 403 || e.status === 401) && e.code !== 'field_not_allowed') {
        forbidden = true;
      }
      error = describeError(e);
    } finally {
      if (mine === seq) loading = false;
    }
  }

  // Reset per-collection state when navigating between collections.
  $effect(() => {
    void name;
    untrack(() => {
      fieldMode = 'columns';
      unreadable = [];
      preview = '';

      rows = [];
      total = null;
      selected = [];
      filterOpen = false;
    });
  });

  // Reload when the URL, the collection's fields or the chosen columns change.
  $effect(() => {
    void name;
    void page.url.search;
    void schemaKey;
    void chosen.join(',');
    void fieldMode;
    if (collection && chosen.length > 0) untrack(() => void load());
  });

  /* ---- URL state ---- */
  async function go(patch: Partial<ListQuery>) {
    const next: ListQuery = { ...query, ...patch };
    if (!('page' in patch)) next.page = 1;
    const state = listQueryToParams(next);
    if (table) state.set('table','1');
    const params = state.toString();
    await goto(`${page.url.pathname}${params ? `?${params}` : ''}`, { reset: false });
  }

  const pages = $derived(pageCount(total ?? 0, query.size));

  let searchText = $derived(query.q);
  let searchTimer: ReturnType<typeof setTimeout> | null = null;
  $effect(() => {
    void name;
    return () => { if (searchTimer) clearTimeout(searchTimer); };
  });
  function onSearch(value: string) {
    searchText = value;
    if (searchTimer) clearTimeout(searchTimer);
    searchTimer = setTimeout(() => void go({ q: value }), 350);
  }

  function sortBy(col: string, additive: boolean) {
    void go({ sort: nextSort(query.sort, col, additive) });
  }

  /* ---- filter ---- */
  let filterOpen = $state(false);
  let draft = $state<FilterState>({ filter: null, valid: true, message: null });
  const filterKey = $derived(JSON.stringify(query.filter));
  const filterActive = $derived(!isEmptyFilter(query.filter));
  const draftChanged = $derived(JSON.stringify(draft.filter) !== filterKey && !(draft.filter === null && query.filter === null));

  function applyFilter() {
    if (!draft.valid) return;
    void go({ filter: draft.filter });
  }

  /* ---- selection / delete ---- */
  let selected = $state<string[]>([]);
  let confirmOpen = $state(false);
  let deleting = $state(false);
  let deleteError = $state<string | null>(null);
  const allSelected = $derived(rows.length > 0 && selected.length === rows.length);

  function toggleAll(on: boolean) {
    selected = on ? rows.map((r) => r.id) : [];
  }

  function toggleRow(id: string, on: boolean) {
    selected = on ? [...selected, id] : selected.filter((x) => x !== id);
  }

  async function deleteSelected() {
    deleting = true;
    deleteError = null;
    try {
      await api.deleteItems(name, selected);
      confirmOpen = false;
      await load();
    } catch (e) {
      deleteError = describeError(e);
    } finally {
      deleting = false;
    }
  }

  const colLabel = generatedName;
  const displayName = $derived(displayNameOf(name, live.schema?.collections));
  const articles = $derived(name === 'articles' || (typeOf.has('title') &&
    ['story','summary','body','content'].some(c => typeOf.get(c) === 'text')));
  let table = $derived(page.url.searchParams.has('table'));
  let preview = $state('');
  const browse = $derived(articles && !table && shownColumns.includes('title'));
  const columns = $derived(browse
    ? ['title','status','views','created_at'].filter(c => shownColumns.includes(c))
    : shownColumns);
  const sort = $derived(formatSort(query.sort) || '-created_at');
  const sorts = $derived([
    ['-created_at','Newest first'], ['created_at','Oldest first'], ['-updated_at','Recently updated'],
    ...(shownColumns.includes('title') ? [['title','Title A–Z'],['-title','Title Z–A']] : []),
    ...(shownColumns.includes('views') ? [['-views','Most viewed']] : [])
  ]);

  function excerpt(row: Item) {
    for (const key of ['summary','story','body','content','slug']) {
      const value = row[key];
      if (shownColumns.includes(key) && typeof value === 'string' && value.trim()) {
        return (key === 'slug' ? '/' : '') + plain(value).trim().slice(0,180);
      }
    }
    return '';
  }

  function resetSearch() {
    if (searchTimer) clearTimeout(searchTimer);
    searchText = '';
    filterOpen = false;
    void go({q:'',status:null,filter:null,days:undefined});
  }

  function editLink(id: string) {
    const params = listQueryToParams(query);
    if (table) params.set('table','1');
    return '/content/' + name + '/' + id + (params.size ? '?' + params : '');
  }

  const buttonClass =
    'aria-pressed:border-transparent aria-pressed:bg-selected aria-pressed:font-semibold aria-pressed:text-link';
  const buttonClass2 =
    'min-h-9.5 rounded-[9px] border-0 bg-transparent px-3.5 py-0 aria-pressed:bg-panel aria-pressed:text-link aria-pressed:shadow-tab';
</script>

<svelte:head>
  <title>{displayName} · Contentera admin</title>
</svelte:head>

<PageHeader title={displayName} description={articles?'Open a title to edit, or use Quick view to read without leaving the list.':''}>
  {#snippet actions()}
    {#if collection}
      <a class="button primary" href="/content/{name}/new" data-testid="new-item"><Icon name="add" size={16} />{articles ? 'New article' : 'New entry'}</a>
    {/if}
  {/snippet}
</PageHeader>

{#if live.schema && !collection}
  <Alert tone="danger">There is no collection called <code>{name}</code>.</Alert>
{:else if !collection}
  <p class="text-muted" role="status">Loading…</p>
{:else}
  {#if hasWorkflow}
    <div class="mb-4 flex flex-wrap items-center gap-1.25" role="group" aria-label="Workflow status">
      <button class={buttonClass} aria-pressed={!statusActive} onclick={()=>go({status:null})}>All</button>
      {#each STATUS_FILTERS as status (status)}
        <button class={buttonClass} aria-pressed={query.status===status} onclick={()=>go({status})}>
          {status[0].toUpperCase()+status.slice(1)}
        </button>
      {/each}
    </div>
  {/if}
  <div class="mb-3 flex flex-wrap items-center gap-3 rounded-lg bg-panel p-4 shadow-card" role="search">
    <label class="relative flex-[1_1_14rem] max-[1216px]:basis-full [&_svg]:pointer-events-none [&_svg]:absolute [&_svg]:top-1/2 [&_svg]:left-3.5 [&_svg]:-translate-y-1/2 [&_svg]:text-muted">
      <span class="sr-only">Search text fields</span>
      <Icon name="search" />
      <input class="w-full border-line-soft bg-page py-0 pr-3.5 pl-11"
        type="search"
        placeholder={articles ? 'Search articles…' : 'Search '+displayName.toLowerCase()+'…'}
        value={searchText}
        oninput={(e) => onSearch(e.currentTarget.value)}
        data-testid="search"
      />
    </label>

    <button
      type="button"
      aria-expanded={filterOpen}
      aria-controls="filter-panel"
      onclick={() => (filterOpen = !filterOpen)}
      data-testid="toggle-filter"
    >
      More filters{filterActive ? ' (active)' : ''}
    </button>

    <select class="max-[1216px]:max-w-[52%] max-[1216px]:min-w-0 max-[1216px]:flex-[1_1_8rem]" aria-label="Date created" value={String(query.days ?? '')} onchange={e=>go({days:parseDays(e.currentTarget.value)})}>
      <option value="">Any date</option>
      <option value="7">Created in last 7 days</option>
      <option value="30">Created in last 30 days</option>
    </select>
    <select class="max-[1216px]:max-w-[52%] max-[1216px]:min-w-0 max-[1216px]:flex-[1_1_8rem]" aria-label="Sort by" value={sort} onchange={e=>go({sort:parseSort(e.currentTarget.value)})}>
      {#if !sorts.some(([key])=>key===sort)}<option value={sort}>Custom order</option>{/if}
      {#each sorts as [key,label] (key)}<option value={key}>{label}</option>{/each}
    </select>
    {#if articles && shownColumns.includes('title')}
      <div class="flex flex-wrap items-center gap-1.25 rounded-md bg-page p-0.75 max-[1216px]:ml-auto" role="group" aria-label="Layout">
        <button class={buttonClass2} aria-pressed={!table} onclick={()=>{table=false;void go({page:query.page})}}>List</button>
        <button class={buttonClass2} aria-pressed={table} onclick={()=>{table=true;void go({page:query.page})}}>Table</button>
      </div>
    {/if}
    {#if !browse}
    <details class="relative">
      <summary class="min-h-11 cursor-pointer list-none rounded-[30px] border border-line-soft bg-panel px-4 py-2.75 text-control font-medium [&::-webkit-details-marker]:hidden">Columns</summary>
      <div class="absolute right-0 z-5 mt-1 max-h-80 min-w-48 overflow-auto rounded-md border border-line-soft bg-panel p-3 shadow-raised">
        <ul class="mx-0 mt-0 mb-2 grid list-none gap-1 p-0">
          {#each columnDefs as c (c.name)}
            <li>
              <label class="flex items-center gap-2 text-fg">
                <input
                  type="checkbox"
                  checked={chosen.includes(c.name)}
                  onchange={(e) => toggleColumn(c.name, e.currentTarget.checked)}
                />
                {colLabel(c.name)}
              </label>
            </li>
          {/each}
        </ul>
        <button type="button" class="small" onclick={() => setColumns(defaultColumns(collection))}>Reset</button>
      </div>
    </details>

    {/if}
  </div>

  {#if filterOpen}
    <section id="filter-panel" class="card mb-3 grid gap-3" aria-label="Filter">
      {#key filterKey}
        <FilterBuilder {fields} initial={query.filter} uid="list-filter" onchange={(s) => (draft = s)} />
      {/key}
      <div class="actions">
        <button type="button" class="primary" onclick={applyFilter} disabled={!draft.valid || !draftChanged} data-testid="apply-filter">Apply filter</button>
        {#if filterActive}
          <button type="button" onclick={() => go({ filter: null })} data-testid="clear-filter">Remove filter</button>
        {/if}
        {#if !draft.valid && draft.message}<span class="field-error">{draft.message}</span>{/if}
      </div>
    </section>
  {:else if filterActive}
    <p class="mx-0 mt-0 mb-3 text-sm wrap-anywhere text-muted">
      <button class="link" data-testid="active-filter" onclick={()=>filterOpen=true}>Review active filter</button>
      <button type="button" class="link" onclick={() => go({ filter: null })}>remove</button>
    </p>
  {/if}

  {#if query.q || filterActive || statusActive || query.days}
    <div class="my-3 flex flex-wrap items-center gap-4 text-sm wrap-anywhere"><span>{total ?? '…'} {total === 1 ? 'result' : 'results'}{query.q ? ' for “'+query.q+'”' : ''}</span>
      <button class="link" onclick={resetSearch}>Reset filters</button>
    </div>
  {/if}
  {#if selected.length > 0}
    <div class="mb-3 flex items-center gap-3 rounded-md bg-info-bg px-3 py-2 text-info-fg" role="status">
      <span>{selected.length} selected</span>
      <button type="button" class="border-line text-danger-fg" onclick={() => (confirmOpen = true)} data-testid="delete-selected">Delete selected</button>
      <button type="button" class="small" onclick={() => (selected = [])}>Clear selection</button>
    </div>
  {/if}

  {#if error}
    <Alert tone="danger" testid="list-error">
      <p>{forbidden ? 'Your role may not read this collection, or the request was refused: ' : ''}{error}</p>
      {#snippet actions()}
        {#if query.sort.length || query.q || filterActive || statusActive || query.days}
          <button type="button" onclick={() => goto(page.url.pathname)}>Reset view</button>
        {/if}
      {/snippet}
    </Alert>
  {/if}

  {#if hiddenByRole}
    <p class="mx-0 mt-0 mb-2 text-sm text-muted">Some columns are hidden because your role may not read those fields.</p>
  {/if}

  <div class="table-wrap" class:browse aria-busy={loading}>
    <table class="data max-[1216px]:[.browse_&]:block" data-testid="items-table">
      <caption class="sr-only">{displayName} items, {total ?? 0} in total</caption>
      <thead class="max-[1216px]:[.browse_&]:hidden">
        <tr>
          <th class="w-10"><input type="checkbox" aria-label="Select all items on this page" checked={allSelected} onchange={(e) => toggleAll(e.currentTarget.checked)} disabled={rows.length === 0} /></th>
          {#each columns as c (c)}
            {@const dir = sortDirection(query.sort, c)}
            <th data-col={c} aria-sort={dir === 'asc' ? 'ascending' : dir === 'desc' ? 'descending' : undefined}>
              {#if typeOf.get(c) === 'json'}
                {colLabel(c)}
              {:else}
                <button
                  type="button"
                  class="min-h-0 cursor-pointer border-0 bg-transparent p-0 [font-family:inherit] [font-size:inherit] [line-height:inherit] font-semibold text-inherit [font-style:inherit] hover:not-disabled:bg-transparent hover:not-disabled:text-fg hover:not-disabled:underline"
                  onclick={(e) => sortBy(c, e.shiftKey)}
                  title="Sort by {colLabel(c)} (shift-click adds a sort key)"
                >
                  {browse && c==='created_at' ? 'Created' : colLabel(c)}<span aria-hidden="true">{dir === 'asc' ? ' ▲' : dir === 'desc' ? ' ▼' : ''}</span>
                </button>
              {/if}
            </th>
          {/each}
          <th><span class="sr-only">Actions</span></th>
        </tr>
      </thead>
      <tbody class="max-[1216px]:[.browse_&]:block">
        {#each rows as row, i (row.id)}
          <tr class="hover:bg-row! [&.checked]:bg-info-bg max-[1216px]:[.browse_tbody_&]:flex max-[1216px]:[.browse_tbody_&]:flex-wrap max-[1216px]:[.browse_tbody_&]:items-center max-[1216px]:[.browse_tbody_&]:border-b max-[1216px]:[.browse_tbody_&]:border-b-line-soft max-[1216px]:[.browse_tbody_&]:p-3" class:checked={selected.includes(row.id)} data-testid="item-row">
            <td class="w-10 max-w-88 overflow-hidden text-ellipsis [.browse_table.data_&]:py-3.5 max-[1216px]:[.browse_table.data_&]:max-w-full max-[1216px]:[.browse_table.data_&]:border-0 max-[1216px]:[.browse_table.data_&]:p-1.5"><input type="checkbox" aria-label="Select item {row.id}" checked={selected.includes(row.id)} onchange={(e) => toggleRow(row.id, e.currentTarget.checked)} /></td>
            {#each columns as c, ci (c)}
              <td class="max-w-88 overflow-hidden text-ellipsis [&.mono]:font-mono [&.mono]:text-sm [&.nowrap]:whitespace-nowrap [.browse_&]:data-[col=title]:w-[55%] [.browse_&]:data-[col=title]:min-w-56 max-[1216px]:[.browse_&]:data-[col=title]:min-w-0 max-[1216px]:[.browse_&]:data-[col=title]:flex-[1_1_calc(100%_-_44px)] max-[1216px]:[.browse_&]:data-[col=views]:after:content-['_views'] [.browse_table.data_&]:py-3.5 max-[1216px]:[.browse_table.data_&]:max-w-full max-[1216px]:[.browse_table.data_&]:border-0 max-[1216px]:[.browse_table.data_&]:p-1.5" data-col={c} class:mono={typeOf.get(c) === 'uuid'} class:nowrap={typeOf.get(c) === 'timestamp'}>
                {#if browse && c==='title'}
                  <div class="flex items-center gap-3.75">
                    <span class="grid size-10 flex-none place-items-center rounded-full bg-selected text-link max-[1216px]:hidden"><Icon name="articles" size={18} /></span>
                    <div class="min-w-0">
                      <a class="font-label wrap-anywhere text-fg no-underline hover:text-link" href={editLink(row.id)}>{row.title || 'Untitled article'}</a>
                      {#if excerpt(row)}<small class="mt-1 block truncate text-sm text-muted">{excerpt(row)}</small>{/if}
                    </div>
                  </div>
                {:else if c==='status' && hasWorkflow && row.status}
                  <span class="inline-block rounded-[24px] bg-page px-2.5 py-1.25 text-xs leading-[1.2] font-label first-letter:uppercase data-[status=published]:bg-ok-bg data-[status=published]:text-ok-fg" data-status={row.status}>{row.status}</span>
                {:else if browse && c==='created_at' && typeof row.created_at==='string'}
                  <time class="text-sm text-muted" datetime={row.created_at} title={formatCell(row.created_at,'timestamp')}>{new Date(row.created_at).toLocaleDateString(undefined,{dateStyle:'medium'})}</time>
                {:else if ci === 0}
                  <a href={editLink(row.id)}>{formatCell(row[c], typeOf.get(c) ?? '') || row.id}</a>
                {:else}
                  {formatCell(row[c], typeOf.get(c) ?? '')}
                {/if}
              </td>
            {/each}
            <td class="row-actions max-w-88 truncate text-right max-[1216px]:[.browse_&]:ml-auto [.browse_table.data_&]:py-3.5 max-[1216px]:[.browse_table.data_&]:max-w-full max-[1216px]:[.browse_table.data_&]:border-0 max-[1216px]:[.browse_table.data_&]:p-1.5">
              {#if browse}<button class="min-h-9 border-transparent bg-transparent px-3 py-0 text-sm text-muted hover:not-disabled:bg-line-soft" onclick={()=>preview=row.id}>Quick view</button>{/if}
              <a class="small [.browse_.row-actions_&]:ml-1.5 [.browse_.row-actions_&]:inline-flex [.browse_.row-actions_&]:min-h-9 [.browse_.row-actions_&]:items-center [.browse_.row-actions_&]:rounded-[30px] [.browse_.row-actions_&]:bg-selected [.browse_.row-actions_&]:px-3.5 [.browse_.row-actions_&]:py-0 [.browse_.row-actions_&]:text-sm [.browse_.row-actions_&]:font-medium [.browse_.row-actions_&]:text-link [.browse_.row-actions_&]:no-underline" href={editLink(row.id)} aria-label="Edit item {i + 1}">Edit</a></td>
          </tr>
        {:else}
          <tr class="max-[1216px]:[.browse_tbody_&]:flex max-[1216px]:[.browse_tbody_&]:flex-wrap max-[1216px]:[.browse_tbody_&]:items-center max-[1216px]:[.browse_tbody_&]:border-b max-[1216px]:[.browse_tbody_&]:border-b-line-soft max-[1216px]:[.browse_tbody_&]:p-3">
            <td colspan={columns.length + 2} class="max-w-88 overflow-hidden p-6 text-center text-ellipsis text-muted [.browse_table.data_&]:py-3.5 max-[1216px]:[.browse_table.data_&]:max-w-full max-[1216px]:[.browse_table.data_&]:border-0 max-[1216px]:[.browse_table.data_&]:p-1.5">
              {#if loading}
                Loading…
              {:else if error}
                No items could be loaded.
              {:else if filterActive || query.q || statusActive || query.days}
                No items match. <button type="button" class="link" onclick={() => goto(page.url.pathname)}>Reset search and filter</button>
              {:else}
                No items yet. <a href="/content/{name}/new">Create the first one</a>.
              {/if}
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  </div>

  <div class="mt-3 flex flex-wrap items-center justify-between gap-3">
    <span class="text-muted" data-testid="range" aria-live="polite">
      {#if total !== null}{rangeLabel(query.page, query.size, total, rows.length)}{/if}
    </span>
    <label class="inline-flex items-center gap-2">
      <span>Per page</span>
      <select value={query.size} onchange={(e) => go({ size: Number(e.currentTarget.value) })}>
        {#each PAGE_SIZES as s (s)}<option value={s}>{s}</option>{/each}
      </select>
    </label>
    <Pagination page={query.page} {pages} onpage={(p) => go({ page: p })} />
  </div>

  {#if preview}
    <ArticlePreview collection={name} id={preview} href={editLink(preview)} close={()=>preview=''}/>
  {/if}
  <ConfirmDialog
    open={confirmOpen}
    title="Delete {selected.length} {selected.length === 1 ? 'item' : 'items'}?"
    confirmLabel="Delete {selected.length === 1 ? 'item' : 'items'}"
    danger
    busy={deleting}
    onconfirm={deleteSelected}
    oncancel={() => {
      confirmOpen = false;
      deleteError = null;
    }}
  >
    <p>The selected {selected.length === 1 ? 'item' : 'items'} will be permanently deleted from <strong>{displayName}</strong>. This cannot be undone.</p>
    {#if deleteError}<Alert tone="danger">{deleteError}</Alert>{/if}
  </ConfirmDialog>
{/if}
