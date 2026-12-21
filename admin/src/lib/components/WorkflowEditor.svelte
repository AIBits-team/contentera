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
</script>

{#snippet scheduleForm()}
          <form onsubmit={(e) => { e.preventDefault(); if (draft) reviewSchedule = true; else void schedule(); }}>
            <p>Times shown in {Intl.DateTimeFormat().resolvedOptions().timeZone}</p>
            <label>Publish at <input type="datetime-local" step="1" bind:value={publishAt} disabled={locked || (liveItem?.status === 'published' && !draft && !publishAt)} /></label>
            <label>Unpublish at <input type="datetime-local" step="1" bind:value={unpublishAt} disabled={locked} /></label>
            <button disabled={locked || (publishAt === local(liveItem?.publish_at) && unpublishAt === local(liveItem?.unpublish_at))}>{draft ? 'Review schedule' : 'Save schedule'}</button>
          </form>
{/snippet}

{#if error}<Alert tone="danger">{error}</Alert>{/if}
{#if conflict || (!busy && !editable)}
  {#if conflict}<p role="alert">The draft changed in another session. Reload the item to review the current version before continuing.</p>{/if}
  <button type="button" disabled={busy} onclick={() => refresh()}>Reload item</button>
{/if}
{#if notice}<Alert tone="ok">{notice}</Alert>{/if}
{#if liveItem && editable}
  {#if draft}
    <div class="line shortcut">
      <Badge tone="warn">{t('Pending changes')}</Badge>
      <button type="button" onclick={() => { reviewPanel?.focus({preventScroll:true}); reviewPanel?.scrollIntoView({block:"start"}) }}>Compare versions ↓</button>
    </div>
  {/if}
  <div class="workspace" class:comparing={!!draft}>
  {#key generation}
    <fieldset disabled={busy || conflict}>
      <ItemForm {collection} locked={busy || conflict} item={editable} expectedVersion={typed ? draft?.version ?? 0 : undefined}
        onsaved={() => { notice = 'Changes saved.'; void refresh(); }}
        onediting={(value) => { editing = value; }}
        onconflict={() => { conflict = true; }}
        oncancel={onback} ondeleted={onback} />
    </fieldset>
  {/key}
  <aside>
  <section class="card" aria-label="Publishing" tabindex="-1" bind:this={reviewPanel}>
    <h2>{draft ? 'Compare versions' : 'Publishing'}</h2>
    {#if typeof liveItem.status === 'string'}<p class="status">Status <strong class="tag">{liveItem.status}</strong></p>{/if}
    {#if editing}<p class="muted">Save your edits before publishing.</p>
    {:else if liveItem.status === 'draft'}<p class="muted">This draft hasn’t been published yet.</p>{/if}
    {#if draft}
      <div class="review">
        <div class="line" role="status">
          <Badge tone="warn">Saved draft</Badge>
          <strong>{t('Version')} {draft.version}</strong>
          {#if draft.updated_at}<span class="muted">{t('Saved')} {formatTimestamp(draft.updated_at)}</span>{/if}
        </div>
        {#if draft.updated_by}<details><summary>Revision details</summary><p class="muted">{t('Last edited by')} {draft.updated_by}</p></details>{/if}
        <p>{canPublish ? 'Readers still see the published version.' : t('A publisher can review and publish these changes.')}
          {t('Only fields you can read are shown.')}</p>
        <div class="versions">
          <VersionDiff published={liveItem} pending={editable} fields={draft.changed_fields} />
        </div>
        {#if editing}<p role="status">{t('Save your edits to update the comparison.')}</p>{/if}
        {#if canPublish && typed}
          <fieldset class="timing" disabled={locked}>
            <legend>When should it go live?</legend>
            <label><input type="radio" bind:group={timing} value="now" /> Publish now</label>
            <label><input type="radio" bind:group={timing} value="later" /> Schedule for later</label>
          </fieldset>
          {#if timing === 'later'}{@render scheduleForm()}{/if}
        {/if}
        <div class="line">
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
        <details><summary>Schedule</summary>
          {@render scheduleForm()}
        </details>
      {/if}
    {/if}
  </section>
  {#if historyError}<p role="status">Revision history unavailable. {historyError}</p>{/if}
  {#if revisions.length}
    <details><summary>Recent revisions</summary>
      <ol>{#each revisions as revision (revision.id)}
        <li>{revision.action} · {formatTimestamp(revision.at)}</li>
      {/each}</ol>
    </details>
  {/if}
  </aside>
  </div>
{:else if busy}
  <p role="status">Loading item workflow…</p>
{/if}

{#if reviewSchedule}
  <ConfirmDialog open title="Review schedule" confirmLabel="Save schedule" {busy}
    oncancel={() => { if (!busy) reviewSchedule = false; }}
    onconfirm={() => { if (!locked) void schedule(); }}>
    <p>{publishAt ? 'Publish on ' + new Date(publishAt).toLocaleString() : 'No publication scheduled'}</p>
    <p>{unpublishAt ? 'Unpublish on ' + new Date(unpublishAt).toLocaleString() : 'No automatic removal'}</p>
    <p>Times shown in {Intl.DateTimeFormat().resolvedOptions().timeZone}. The schedule applies to this item, including later edits.</p>
  </ConfirmDialog>
{/if}

{#if confirm}
  <ConfirmDialog open title={confirmationTitle(confirm)}
    confirmLabel={confirm === 'publish' && draft ? t('Approve and publish') : t('Confirm')}
    danger={confirm !== 'publish'} {busy} oncancel={() => { if (!busy) confirm = null; }}
    onconfirm={() => { if (confirm && !busy) void transition(confirm); }}>
    {#if draft && liveItem && editable && (confirm === 'publish' || confirm === 'discard')}
      <p>{confirm === 'publish' ? t('All saved changes will go live immediately.') : t('The published item will stay live. This removes the shared draft.')}
        {t('Only fields you can read are shown.')}</p>
      <VersionDiff published={liveItem} pending={editable} fields={draft.changed_fields} />
    {/if}
  </ConfirmDialog>
{/if}

<style>
  .workspace:has(:global(.writing)) { grid-template-columns:minmax(0,1fr) }
  .workspace:has(:global(.writing)) aside { margin-top:-8px }
  .workspace:has(:global(.writing)) section { display:flex; align-items:center; flex-wrap:wrap }
  .workspace:has(:global(.writing)) section > :global(button) { width:auto }
  .workspace:has(:global(.writing)) .status { gap:8px }

  .workspace { display:grid; gap:24px; grid-template-columns:minmax(0,1fr) minmax(270px,30%); align-items:start }
  aside { min-width:0; display:grid; gap:16px; overflow-wrap:anywhere }
  .workspace section { gap:16px; border-radius:18px; padding:22px; justify-items:stretch }
  .workspace section > :global(button) { width:100% }
  h2 { margin:0; font-size:1.08rem }
  .status { display:flex; justify-content:space-between; align-items:center }
  .tag { color:var(--accent); text-transform:capitalize; padding:4px 11px; background:color-mix(in srgb,var(--accent) 10%,transparent); border:0 }
  .tag::before { content:'●'; font-size:10px; margin-right:6px }
  .muted { font-size:var(--text-sm) }
  .workspace aside { padding-top:10px }
  .workspace section > details { border-top:1px solid var(--border); padding-top:14px }
  .workspace section > :global(button) { border-radius:10px }

  p { margin:0 }
  details { min-width:0; font-size:var(--text-sm) }
  summary { cursor:pointer; font-weight:600 }
  form { padding-top:12px; min-width:0 }
  form label,form input { max-width:100%; min-width:0; width:100% }
  form input { margin-top:4px }
  @media(max-width:72rem) { .workspace { grid-template-columns:minmax(0,1fr) } }

  section, form { display: grid; gap: var(--space-2); justify-items: start; }
  fieldset { border: 0; margin: 0; padding: 0; min-width: 0; }
  section { grid-template-columns: minmax(0, 1fr); }
  .review { width: 100%; overflow-wrap: anywhere; }
  .line { display: flex; flex-wrap: wrap; align-items: center; gap: var(--space-2); }
  .timing { display:flex; gap:12px; flex-wrap:wrap }
  .timing legend { font-weight:650; margin-bottom:10px }
  .timing label { padding:10px 16px; border:1px solid var(--border); border-radius:12px; cursor:pointer }
  .timing label:has(:checked) { border-color:var(--accent); background:color-mix(in srgb,var(--accent) 7%,transparent) }
  .timing input { width:auto; accent-color:var(--accent) }
  .comparing { grid-template-columns:minmax(0,1fr) }
  .comparing section { display:flex; flex-wrap:wrap; align-items:center }
  .comparing .status { margin-left:auto; gap:8px }
  .comparing section > :global(button) { width:auto; font-size:var(--text-sm) }
  .shortcut { margin-bottom:14px; justify-content:flex-end }
  .shortcut button { color:var(--accent); font-weight:600 }
  .review { display:grid; gap:12px; min-width:0 }
  .versions { margin-block:8px; min-width:0 }
  section:focus { scroll-margin-block:90px; outline:2px solid var(--accent) }
.workspace section.card {border:1px solid var(--border-soft);border-radius:20px;padding:22px}
.workspace .status strong {background:var(--selected);color:var(--accent);border:0;border-radius:18px;text-transform:capitalize;padding:5px 12px}
.workspace .timing {padding:16px;background:var(--surface-2);border-radius:14px}
</style>
