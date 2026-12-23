<script lang="ts">
  import { displayNameOf } from '#lib/collection-name.ts';
  import Icon from '#lib/components/Icon.svelte';
  import Alert from '#lib/components/kit/Alert.svelte';
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import { ApiError, api, describeError, type Item } from '#lib/api/index.ts';
  import WorkflowEditor from '#lib/components/WorkflowEditor.svelte';
  import ItemForm from '#lib/components/ItemForm.svelte';
  import { flash } from '#lib/stores/flash.ts';
  import { live } from '#lib/stores/live.svelte.ts';

  const name = $derived(page.params.collection ?? '');
  const listUrl = $derived('/content/' + name + page.url.search);
  const id = $derived(page.params.id ?? '');
  const collection = $derived(live.schema?.collections.find((c) => c.name === name));
  const label = $derived(displayNameOf(name, live.schema?.collections));

  let item = $state<Item | null>(null);
  let loading = $state(true);
  let error = $state<string | null>(null);
  let notFound = $state(false);
  /** Just created, but the role may not read the row back (outside its read filter or fields). */
  let createdUnreadable = $state(false);
  let justSaved = $state(false);
  let seq = 0;

  async function load(collectionName: string, itemId: string) {
    const mine = ++seq;
    loading = true;
    item = null;
    justSaved = false;
    error = null;
    notFound = false;
    createdUnreadable = false;
    const justCreated = flash.takeCreated(itemId);
    try {
      const result = await api.getItem(collectionName, itemId);
      if (mine === seq) item = result;
    } catch (e) {
      if (mine !== seq) return;
      item = null;
      if (justCreated && e instanceof ApiError && (e.status === 404 || e.status === 403)) createdUnreadable = true;
      else if (e instanceof ApiError && e.status === 404) notFound = true;
      else if (e instanceof ApiError && e.status === 403) error = 'Your role may not read this item.';
      else error = describeError(e);
    } finally {
      if (mine === seq) loading = false;
    }
  }

  $effect(() => {
    void load(name, id);
  });
</script>

<svelte:head>
  <title>Edit {label} item · Contentera admin</title>
</svelte:head>

<nav class="crumbs" aria-label="Breadcrumb">
  <a class="back" href={listUrl}><Icon name="chevron-left" size={16} />{label}</a>
  {#if item && collection}<a class="button small" href={`/omni?collection=${encodeURIComponent(name)}&item=${encodeURIComponent(id)}`}>Announce this item</a>{/if}
</nav>
<h1>{name==='articles'?'Edit article':'Edit entry'}</h1>

{#if loading && !item}
  <p class="muted" role="status">Loading…</p>
{:else if createdUnreadable}
  <Alert tone="ok" testid="created-unreadable">
    The item was created. Your role may not read it back, so it cannot be shown here. <a href={listUrl}>Back to {label}</a>
  </Alert>
{:else if notFound}
  <Alert tone="danger">This item does not exist, or you may not see it. <a href={listUrl}>Back to {label}</a></Alert>
{:else if error}
  <Alert tone="danger">{error}</Alert>
{:else if item && collection}

  {#if collection.workflow === 'draft_publish'}
    {#key JSON.stringify([name, id, collection.mode])}
      <WorkflowEditor {collection} {item} onback={() => goto(listUrl)} />
    {/key}
  {:else}
  {#if justSaved}<Alert tone="ok" testid="saved">Saved.</Alert>{/if}
  {#key item.updated_at}
    <ItemForm
      {collection}
      {item}
      onsaved={(saved) => {
        // The server answers with the stored item (the fields this role may read).
        item = { ...item, ...saved };
        justSaved = true;
      }}
      ondeleted={() => goto(listUrl)}
      oncancel={() => goto(listUrl)}
    />
  {/key}
  {/if}
{:else if live.schema && !collection}
  <Alert tone="danger">There is no collection called <code>{name}</code>.</Alert>
{/if}

<style>
  .crumbs a:first-child { font-weight:600 }
  h1 { position:absolute; width:1px; height:1px; overflow:hidden; clip-path:inset(50%) }
  .crumbs {
    display:flex;
    justify-content:space-between;
    align-items:center;
    gap:12px;
    flex-wrap:wrap;

    font-size: var(--text-sm);
    margin-bottom: var(--space-2);
    color: var(--text-muted);
  }
</style>
