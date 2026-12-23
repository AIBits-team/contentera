<script lang="ts">
  import { t } from '#lib/overview.ts';
  import Alert from '#lib/components/kit/Alert.svelte';
  import { onMount } from 'svelte';
  import { api, ApiError, describeError, type Collection, type Item } from '#lib/api/index.ts';
  import { formatTimestamp, isoToLocalInput, localInputToIso } from '#lib/datetime.ts';
  import VersionDiff from './VersionDiff.svelte';
  import Button from './kit/Button.svelte';
  import Badge from './kit/Badge.svelte';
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
  let reviewPanel = $state<HTMLElement>();
  let editing = $state(false);
  let conflict = $state(false);
  let error = $state('');
  let notice = $state('');
  let generation = $state(0);
  let confirm = $state<Action | null>(null);
  let timing = $state<'now' | 'later'>('now');
  let reviewSchedule = $state(false);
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
      timing = publishAt && pending ? 'later' : 'now';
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
      reviewSchedule = false;
      confirm = null;
      busy = false;
    }
  }

  function confirmationTitle(action: Action) {
    if (action === 'discard') return t('Discard pending changes?');
    if (action === 'publish' && draft) return t('Publish version {version}?').replace('{version}', String(draft.version));
    return `${action[0].toUpperCase() + action.slice(1)} this item?`;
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

  const labelClass =
    'flex cursor-pointer items-center gap-2 rounded-md border border-line px-4 py-2.5 has-[:checked]:border-accent has-[:checked]:bg-selected';
</script>

{#snippet scheduleForm()}
          <form class="grid min-w-0 justify-items-start gap-2 pt-3" onsubmit={(e) => { e.preventDefault(); if (draft) reviewSchedule = true; else void schedule(); }}>
            <p class="m-0">Times shown in {Intl.DateTimeFormat().resolvedOptions().timeZone}</p>
            <label class="w-full max-w-full min-w-0">Publish at <input class="mt-1 w-full max-w-full" type="datetime-local" step="1" bind:value={publishAt} disabled={locked || (liveItem?.status === 'published' && !draft && !publishAt)} /></label>
            <label class="w-full max-w-full min-w-0">Unpublish at <input class="mt-1 w-full max-w-full" type="datetime-local" step="1" bind:value={unpublishAt} disabled={locked} /></label>
            <button disabled={locked || (publishAt === local(liveItem?.publish_at) && unpublishAt === local(liveItem?.unpublish_at))}>{draft ? 'Review schedule' : 'Save schedule'}</button>
          </form>
{/snippet}

{#if error}<Alert tone="danger">{error}</Alert>{/if}
{#if conflict || (!busy && !editable)}
  {#if conflict}<p class="m-0" role="alert">The draft changed in another session. Reload the item to review the current version before continuing.</p>{/if}
  <button type="button" disabled={busy} onclick={() => refresh()}>Reload item</button>
{/if}
{#if notice}<Alert tone="ok">{notice}</Alert>{/if}
{#if liveItem && editable}
  {#if draft}
    <div class="mb-3.5 flex flex-wrap items-center justify-end gap-2">
      <Badge tone="warn">{t('Pending changes')}</Badge>
      <button class="font-semibold text-link" type="button" onclick={() => { reviewPanel?.focus({preventScroll:true}); reviewPanel?.scrollIntoView({block:"start"}) }}>Compare versions ↓</button>
    </div>
  {/if}
  <div class="workspace grid grid-cols-[minmax(0,1fr)_minmax(270px,30%)] items-start gap-6 has-[.writing]:grid-cols-1 max-[1152px]:grid-cols-1 [&.comparing]:grid-cols-1" class:comparing={!!draft}>
  {#key generation}
    <fieldset class="m-0 min-w-0 border-0 p-0" disabled={busy || conflict}>
      <ItemForm {collection} locked={busy || conflict} item={editable} expectedVersion={typed ? draft?.version ?? 0 : undefined}
        onsaved={() => { notice = 'Changes saved.'; void refresh(); }}
        onediting={(value) => { editing = value; }}
        onconflict={() => { conflict = true; }}
        oncancel={onback} ondeleted={onback} />
    </fieldset>
  {/key}
  <aside class="grid min-w-0 gap-4 pt-2.5 wrap-anywhere [.workspace:has(.writing)_&]:-mt-2">
  <section class="card grid grid-cols-1 justify-items-stretch gap-4 p-6 focus:[scroll-margin-block:90px] focus:outline-2 focus:outline-link [&>button]:w-full [.comparing_&]:flex [.comparing_&]:flex-wrap [.comparing_&]:items-center [.comparing_&]:[&>button]:w-auto [.comparing_&]:[&>button]:text-sm [.workspace:has(.writing)_&]:flex [.workspace:has(.writing)_&]:flex-wrap [.workspace:has(.writing)_&]:items-center [.workspace:has(.writing)_&]:[&>button]:w-auto" aria-label="Publishing" tabindex="-1" bind:this={reviewPanel}>
    <h2 class="m-0 text-card">{draft ? 'Compare versions' : 'Publishing'}</h2>
    {#if typeof liveItem.status === 'string'}<p class="status m-0 flex items-center justify-between [.comparing_&]:ml-auto [.comparing_&]:gap-2 [.workspace:has(.writing)_&]:gap-2">Status <strong class="tag rounded-[24px] border-0 bg-selected px-2.5 py-1.25 text-xs font-label text-link capitalize before:mr-1.5 before:text-[10px] before:content-['●']">{liveItem.status}</strong></p>{/if}
    {#if editing}<p class="m-0 text-sm text-muted">Save your edits before publishing.</p>
    {:else if liveItem.status === 'draft'}<p class="m-0 text-sm text-muted">This draft hasn’t been published yet.</p>{/if}
    {#if draft}
      <div class="grid w-full min-w-0 gap-3 wrap-anywhere">
        <div class="flex flex-wrap items-center gap-2" role="status">
          <Badge tone="warn">Saved draft</Badge>
          <strong>{t('Version')} {draft.version}</strong>
          {#if draft.updated_at}<span class="text-sm text-muted">{t('Saved')} {formatTimestamp(draft.updated_at)}</span>{/if}
        </div>
        {#if draft.updated_by}<details class="min-w-0 text-sm"><summary class="cursor-pointer font-semibold">Revision details</summary><p class="m-0 text-sm text-muted">{t('Last edited by')} {draft.updated_by}</p></details>{/if}
        <p class="m-0">{canPublish ? 'Readers still see the published version.' : t('A publisher can review and publish these changes.')}
          {t('Only fields you can read are shown.')}</p>
        <div class="my-2 min-w-0">
          <VersionDiff published={liveItem} pending={editable} fields={draft.changed_fields} />
        </div>
        {#if editing}<p class="m-0" role="status">{t('Save your edits to update the comparison.')}</p>{/if}
        {#if canPublish && typed}
          <fieldset class="m-0 min-w-0 border-0 p-0" disabled={locked}>
            <legend class="mb-2.5 p-0 font-semibold">When should it go live?</legend>
            <div class="flex flex-wrap gap-3">
            <label class={labelClass}><input class="w-auto accent-accent" type="radio" bind:group={timing} value="now" /> Publish now</label>
            <label class={labelClass}><input class="w-auto accent-accent" type="radio" bind:group={timing} value="later" /> Schedule for later</label>
            </div>
          </fieldset>
          {#if timing === 'later'}{@render scheduleForm()}{/if}
        {/if}
        <div class="flex flex-wrap items-center gap-2">
          {#if canPublish && timing === 'now'}
            <Button variant="primary" disabled={locked} onclick={() => confirm = 'publish'}>{t('Approve and publish')}</Button>
          {/if}
          <Button disabled={locked} onclick={() => confirm = 'discard'}>{t('Discard pending changes')}</Button>
        </div>
      </div>
    {/if}
    {#if canPublish}
      {#if liveItem.status !== 'published' && !draft}
        <Button variant="primary" disabled={locked} onclick={() => confirm = 'publish'}>{t('Publish')}</Button>
      {/if}
      {#if liveItem.status === 'published' || liveItem.status === undefined}
        <button type="button" disabled={locked} onclick={() => confirm = 'unpublish'}>Unpublish</button>
        <button type="button" disabled={locked} onclick={() => confirm = 'archive'}>Archive</button>
      {/if}
      {#if typed && !draft}
        <details class="min-w-0 border-t border-line-soft pt-3.5 text-sm"><summary class="cursor-pointer font-semibold">Schedule</summary>
          {@render scheduleForm()}
        </details>
      {/if}
    {/if}
  </section>
  {#if historyError}<p class="m-0" role="status">Revision history unavailable. {historyError}</p>{/if}
  {#if revisions.length}
    <details class="min-w-0 text-sm"><summary class="cursor-pointer font-semibold">Recent revisions</summary>
      <ol>{#each revisions as revision (revision.id)}
        <li>{revision.action} · {formatTimestamp(revision.at)}</li>
      {/each}</ol>
    </details>
  {/if}
  </aside>
  </div>
{:else if busy}
  <p class="m-0" role="status">Loading item workflow…</p>
{/if}

{#if reviewSchedule}
  <ConfirmDialog open title="Review schedule" confirmLabel="Save schedule" {busy}
    oncancel={() => { if (!busy) reviewSchedule = false; }}
    onconfirm={() => { if (!locked) void schedule(); }}>
    <p class="m-0">{publishAt ? 'Publish on ' + new Date(publishAt).toLocaleString() : 'No publication scheduled'}</p>
    <p class="m-0">{unpublishAt ? 'Unpublish on ' + new Date(unpublishAt).toLocaleString() : 'No automatic removal'}</p>
    <p class="m-0">Times shown in {Intl.DateTimeFormat().resolvedOptions().timeZone}. The schedule applies to this item, including later edits.</p>
  </ConfirmDialog>
{/if}

{#if confirm}
  <ConfirmDialog open title={confirmationTitle(confirm)}
    confirmLabel={confirm === 'publish' && draft ? t('Approve and publish') : t('Confirm')}
    danger={confirm !== 'publish'} {busy} oncancel={() => { if (!busy) confirm = null; }}
    onconfirm={() => { if (confirm && !busy) void transition(confirm); }}>
    {#if draft && liveItem && editable && (confirm === 'publish' || confirm === 'discard')}
      <p class="m-0">{confirm === 'publish' ? t('All saved changes will go live immediately.') : t('The published item will stay live. This removes the shared draft.')}
        {t('Only fields you can read are shown.')}</p>
      <VersionDiff published={liveItem} pending={editable} fields={draft.changed_fields} />
    {/if}
  </ConfirmDialog>
{/if}
