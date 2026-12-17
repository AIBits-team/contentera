<script lang="ts">
  import Alert from '#lib/components/kit/Alert.svelte';
  import { onMount } from 'svelte';
  import { api, ApiError, describeError, type Collection, type Item } from '#lib/api/index.ts';
  import { formatTimestamp, isoToLocalInput, localInputToIso } from '#lib/datetime.ts';
  import ItemForm from './ItemForm.svelte';
  import ConfirmDialog from './ConfirmDialog.svelte';

  let { collection, item, onback }: { collection: Collection; item: Item; onback: () => void } = $props();
  type Action = 'publish' | 'unpublish' | 'archive' | 'discard';
  let liveItem = $state<Item>();
  let editable = $state<Item>();
  let draft = $state<Awaited<ReturnType<typeof api.draftInfo>>>(null);
  let revisions = $state<Awaited<ReturnType<typeof api.itemRevisions>>>([]);
  let historyError = $state('');
  let historyRequest = 0;
  let canPublish = $state(false);
  let busy = $state(false);
  let editing = $state(false);
  let conflict = $state(false);
  let error = $state('');
  let notice = $state('');
  let generation = $state(0);
  let confirm = $state<Action | null>(null);
  let publishAt = $state('');
  let unpublishAt = $state('');
  const typed = $derived(collection.mode !== 'flex');
  const locked = $derived(busy || editing || conflict);
  const local = (value: unknown) => typeof value === 'string' ? isoToLocalInput(value) : '';

  async function refresh(initial?: Item) {
    busy = true;
    error = '';
    try {
      const [current, pending, allowed] = await Promise.all([
        initial ?? api.getItem(collection.name, item.id),
        typed ? api.draftInfo(collection.name, item.id) : null,
        api.canPublish(collection.name, item.id)
      ]);
      const preview = pending ? await api.getItem(collection.name, item.id, 'draft') : current;
      liveItem = current;
      editable = preview;
      draft = pending;
      canPublish = allowed;
      revisions = [];
      historyError = '';
      const request = ++historyRequest;
      void api.itemRevisions(collection.name, item.id).then(
        (history) => { if (request === historyRequest) revisions = history; },
        (e) => { if (request === historyRequest) historyError = describeError(e); }
      );
      publishAt = local(current.publish_at);
      unpublishAt = local(current.unpublish_at);
      editing = false;
      conflict = false;
      generation++;
    } catch (e) {
      // The new state is unknown after a write or a visibility change.
      liveItem = undefined;
      editable = undefined;
      error = describeError(e);
    } finally {
      busy = false;
    }
  }

  onMount(() => { void refresh(item); });

  async function mutate(change: () => Promise<unknown>, message: string) {
    busy = true;
    notice = '';
    error = '';
    try {
      await change();
      notice = message;
      await refresh();
    } catch (e) {
      conflict = e instanceof ApiError && e.code === 'version_conflict';
      error = describeError(e);
    } finally {
      confirm = null;
      busy = false;
    }
  }

  function transition(action: Action) {
    return mutate(() => api.transitionItem(collection.name, item.id, action, typed ? draft?.version ?? 0 : undefined), {
      publish: 'Published.', unpublish: 'Moved to draft.', archive: 'Archived.', discard: 'Pending changes discarded.'
    }[action]);
  }

  function schedule() {
    const dates: { publish_at?: string | null; unpublish_at?: string | null } = {};
    if (publishAt !== local(liveItem?.publish_at)) dates.publish_at = publishAt ? localInputToIso(publishAt) : null;
    if (unpublishAt !== local(liveItem?.unpublish_at)) dates.unpublish_at = unpublishAt ? localInputToIso(unpublishAt) : null;
    return mutate(() => api.scheduleItem(collection.name, item.id, dates), 'Schedule saved.');
  }
</script>

{#if error}<Alert tone="danger">{error}</Alert>{/if}
{#if conflict || (!busy && !editable)}
  {#if conflict}<p role="alert">The draft changed in another session. Reload the item to review the current version before continuing.</p>{/if}
  <button type="button" disabled={busy} onclick={() => refresh()}>Reload item</button>
{/if}
{#if notice}<Alert tone="ok">{notice}</Alert>{/if}
{#if liveItem && editable}
  <section class="card" aria-label="Publishing">
    {#if typeof liveItem.status === 'string'}<p>Status <strong class="tag">{liveItem.status}</strong></p>{/if}
    {#if draft}
      <p role="status"><strong>Pending changes</strong> · Version {draft.version}</p>
      <details>
        <summary>Preview pending changes</summary>
        <dl>{#each draft.changed_fields as field (field)}
          <dt>{field}</dt><dd>{JSON.stringify(editable[field])}</dd>
        {/each}</dl>
      </details>
      <button type="button" disabled={locked} onclick={() => confirm = 'discard'}>Discard pending changes</button>
    {/if}
    {#if canPublish}
      {#if liveItem.status !== 'published' || draft}
        <button type="button" class="primary" disabled={locked} onclick={() => confirm = 'publish'}>Publish</button>
      {/if}
      {#if liveItem.status === 'published' || liveItem.status === undefined}
        <button type="button" disabled={locked} onclick={() => confirm = 'unpublish'}>Unpublish</button>
        <button type="button" disabled={locked} onclick={() => confirm = 'archive'}>Archive</button>
      {/if}
      {#if typed}
        <details><summary>Schedule</summary>
          <form onsubmit={(e) => { e.preventDefault(); void schedule(); }}>
            <label>Publish at <input type="datetime-local" step="1" bind:value={publishAt} disabled={locked || (liveItem.status === 'published' && !draft && !publishAt)} /></label>
            <label>Unpublish at <input type="datetime-local" step="1" bind:value={unpublishAt} disabled={locked} /></label>
            <button disabled={locked || (publishAt === local(liveItem.publish_at) && unpublishAt === local(liveItem.unpublish_at))}>Save schedule</button>
          </form>
        </details>
      {/if}
    {/if}
  </section>
  {#key generation}
    <fieldset disabled={busy || conflict}>
      <ItemForm {collection} item={editable} expectedVersion={typed ? draft?.version ?? 0 : undefined}
        onsaved={() => { notice = 'Changes saved.'; void refresh(); }}
        onediting={(value) => { editing = value; }}
        onconflict={() => { conflict = true; }}
        oncancel={onback} ondeleted={onback} />
    </fieldset>
  {/key}
  {#if historyError}<p role="status">Revision history unavailable. {historyError}</p>{/if}
  {#if revisions.length}
    <details><summary>Recent revisions</summary>
      <ol>{#each revisions as revision (revision.id)}
        <li>{revision.action} · {formatTimestamp(revision.at)}</li>
      {/each}</ol>
    </details>
  {/if}
{:else if busy}
  <p role="status">Loading item workflow…</p>
{/if}

{#if confirm}
  <ConfirmDialog open title={confirm === 'discard' ? 'Discard pending changes?' : `${confirm[0].toUpperCase() + confirm.slice(1)} this item?`}
    danger={confirm !== 'publish'} {busy} oncancel={() => { if (!busy) confirm = null; }}
    onconfirm={() => { if (confirm && !busy) void transition(confirm); }}>
    {#if confirm === 'discard'}<p>The published item will stay live.</p>{/if}
  </ConfirmDialog>
{/if}

<style>
  section, form { display: grid; gap: var(--space-2); justify-items: start; }
  fieldset { border: 0; margin: var(--space-3) 0; padding: 0; min-width: 0; }
  dd { margin-inline-start: var(--space-3); overflow-wrap: anywhere; }
</style>
