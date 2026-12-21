<script lang="ts">
  import Studio from '#lib/studio/Studio.svelte';
  import Media from '#lib/studio/Media.svelte';
  import Reading from '#lib/studio/Reading.svelte';
  import { isRich, plain, type Picture } from '#lib/studio/content.ts';
  import '#lib/studio/prose.css';
  import { tick } from 'svelte';
  import { formatTimestamp } from '#lib/datetime.ts';
  import { pickLabelField } from '#lib/items/labels.ts';
  import Alert from '#lib/components/kit/Alert.svelte';
  import { untrack } from 'svelte';
  import { ApiError, api, describeError, managedKeyFields, type Collection, type Item } from '#lib/api/index.ts';
  import {
    buildFormFields,
    initialValues,
    isDirty,
    mapServerErrors,
    toPayload,
    validateValues,
    type FieldErrors,
    type RawValues
  } from '#lib/items/form.ts';
  import {
    initialRelationValues,
    moveRelationErrors,
    relationFields,
    relationPayload,
    relationsDirty,
    validateRelationValues,
    type RelationValues
  } from '#lib/items/relations.ts';
  import { live } from '#lib/stores/live.svelte.ts';
  import ConfirmDialog from './ConfirmDialog.svelte';
  import FieldInput from './FieldInput.svelte';
  import RelationInput from './RelationInput.svelte';

  interface Props {
    collection: Collection;
    /** Absent when creating. */
    item?: Item | null;
    /** Called with the saved item (after create or update). */
    onsaved: (item: Item, mode: 'create' | 'update') => void;
    locked?: boolean;
    expectedVersion?: number;
    onediting?: (editing: boolean) => void;
    onconflict?: () => void;
    ondeleted?: () => void;
    oncancel: () => void;
  }

  let { collection, locked = false, item = null, expectedVersion, onediting, onconflict, onsaved, ondeleted, oncancel }: Props = $props();

  const uid = $props.id();
  const mode = $derived(item ? 'update' : 'create');
  // The key fields of many-to-one relations are edited through their relation, not as a raw uuid.
  const fields = $derived(buildFormFields(collection).filter((f) => !managedKeyFields(collection).has(f.name)));
  const relations = $derived(relationFields(collection));

  // The form is created for one item; the page remounts it (with {#key}) when the item changes.
  const initial = untrack(() => initialValues(fields, item));
  const initialRelations = untrack(() => initialRelationValues(relations, item));
  let values = $state<RawValues>({ ...initial });
  let relationValues = $state<RelationValues>({ ...initialRelations });
  let errors = $state<FieldErrors>({});
  let relationErrors = $state<FieldErrors>({});
  let general = $state<string[]>([]);
  let busy = $state(false);
  let confirmDelete = $state(false);
  let deleting = $state(false);
  let deleteError = $state<string | null>(null);

  let layout = $state<'Studio'|'Focus'|'Live preview'>('Studio');
  let media = $state<Media>();
  let cover=$state<Picture|null>(null);
  let studio = $state<Studio>();
  const body = $derived(fields.find(f=>f.kind==='textarea' && ['story','body','content'].includes(f.name)));
  const studioEnabled = $derived(!!body && fields.some(f=>f.name==='title'));
  let preview = $state(false);
  const headline = $derived(pickLabelField(collection));

  function display(value: string | boolean, kind: string) {
    if (kind === 'tristate' || kind === 'checkbox') return String(value) === 'true' ? 'Yes' : 'No';
    if (kind === 'datetime') return formatTimestamp(String(value));
    return String(value);
  }

  const prose = $derived(fields.filter(f => f.kind==='textarea' && ['summary','story','body','content'].includes(f.name)));
  const words = $derived(prose.reduce((count,f) => count + (plain(values[f.name]).match(/\S+/g)?.length ?? 0),0));
  const dirty = $derived(isDirty(initial, values) || relationsDirty(initialRelations, relationValues));
  const invalidCount = $derived(Object.keys(errors).length + Object.keys(relationErrors).length);

  $effect(() => onediting?.(dirty || busy || deleting));

  /** Move focus to the first invalid control; a relation is addressed as `rel-<name>`. */
  async function focusFirst(names: string[]) {
    preview = false;
    await tick();
    const first = names[0];
    if (first) document.getElementById(uid + '-' + first)?.focus();
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    // A form nested in this one (inline create inside a relation picker) must not reach this handler.
    event.stopPropagation();
    general = [];
    errors = validateValues(fields, values);
    relationErrors = validateRelationValues(relations, relationValues);
    if (studioEnabled && new TextEncoder().encode(JSON.stringify(values)).length > 1800000) {
      general=['This entry is too large to save. Remove an image or choose a smaller file.'];
      return;
    }
    if (invalidCount > 0) {
      focusFirst([...Object.keys(errors), ...Object.keys(relationErrors).map((name) => 'rel-' + name)]);
      return;
    }
    const payload = { ...toPayload(fields, values, mode, item), ...relationPayload(relations, relationValues, mode, item) };
    if (mode === 'update' && Object.keys(payload).length === 0) {
      general = ['Nothing has changed.'];
      return;
    }
    busy = true;
    try {
      const result = item
        ? await api.updateItem(collection.name, item.id, payload, expectedVersion)
        : await api.createItem(collection.name, payload);
      onsaved(result, mode);
    } catch (e) {
      if (e instanceof ApiError && e.code === 'version_conflict') onconflict?.();
      // The server names the key of a relation (author_id, tags) in details.field.
      const mapped = mapServerErrors(e, [...fields, ...relations.map((r) => ({ name: r.key }))]);
      const split = moveRelationErrors(mapped.fields, relations);
      errors = split.fields;
      relationErrors = split.relations;
      general = mapped.general;
      focusFirst([...Object.keys(split.fields), ...Object.keys(split.relations).map((name) => 'rel-' + name)]);
    } finally {
      busy = false;
    }
  }

  async function remove() {
    if (!item) return;
    deleting = true;
    deleteError = null;
    try {
      await api.deleteItem(collection.name, item.id);
      confirmDelete = false;
      ondeleted?.();
    } catch (e) {
      deleteError = e instanceof ApiError && e.status === 403 ? 'Your role may not delete this item.' : describeError(e);
    } finally {
      deleting = false;
    }
  }
</script>

{#snippet reader()}
      <article aria-label="Entry preview">
        <p class="kicker">{collection.name.replaceAll('_',' ')}</p>
        <h2>{(headline && values[headline]) || 'Untitled entry'}</h2>
        {#each fields as f (f.name)}
          {@const value = values[f.name]}
          {#if f.name !== headline && value !== '' && value !== undefined}
            <div class="reading" class:lead={f.name==='summary'}>
              {#if !['summary','story','body'].includes(f.name)}<strong>{f.name.replaceAll('_',' ')}</strong>{/if}
              {#if isRich(value)}<Reading {value}/>{:else}<p>{display(value,f.kind)}</p>{/if}
            </div>
          {/if}
        {/each}
        {#if !fields.some(f=>values[f.name] !== '' && values[f.name] !== undefined)}
          <p class="muted">Start writing in Edit to see your entry here.</p>
        {/if}
      </article>
{/snippet}

<form class:writing={studioEnabled && !preview} class:focus={studioEnabled && layout==='Focus' && !preview}
  class:live={studioEnabled && layout==='Live preview' && !preview} onsubmit={submit} novalidate data-testid="item-form" aria-label={mode === 'create' ? `New ${collection.name} item` : `Edit ${collection.name} item`}>
  <div class="toolbar">
    <div class="tabs" role="group" aria-label="Entry view">
      <button type="button" aria-pressed={!preview} onclick={()=>preview=false}><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 16 16 4a3 3 0 0 1 4 4L8 20l-5 1zM14 6l4 4"/></svg>Edit</button>
      <button type="button" aria-pressed={preview} onclick={()=>preview=true}><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M2 12Q12 -3 22 12Q12 27 2 12Z"/><circle cx="12" cy="12" r="3"/></svg>Preview</button>
    </div>
    {#if studioEnabled && !preview}
      <select aria-label="Writing mode" bind:value={layout}>
        <option>Studio</option><option>Focus</option><option>Live preview</option>
      </select>
      <button type="button" disabled={busy || locked} onclick={()=>media?.show()}>Media</button>
    {/if}
    <span class="state" class:dirty role="status">{dirty ? 'Unsaved changes' : item ? 'Saved' : 'New entry'}</span>
    <button type="submit" class="primary" disabled={busy || (mode === 'update' && !dirty)} data-testid="save-item">
      {busy ? 'Saving…' : mode === 'create' ? (collection.workflow === 'draft_publish' ? 'Save draft' : 'Create entry') : collection.workflow === 'draft_publish' && item?.status==='draft' ? 'Save draft' : 'Save changes'}
    </button>
  </div>
  <div class="page-grid">
  <div class="paper">
    <div class="paper-head">
      <strong>{collection.name.replaceAll('_',' ')}</strong>
      {#if item?.status && collection.workflow==='draft_publish'}<span>{item.status}</span>{/if}
      {#if studioEnabled && words>0}<small>{Math.ceil(words/220)} min read</small>{/if}
    </div>
  {#if fields.length === 0 && relations.length === 0}
    <p class="muted">This collection has no fields yet.</p>
  {/if}

  <div class="fields">
    {#if preview}
      {@render reader()}
    {:else}
    {#if studioEnabled}
<div class="cover">    <button type="button" disabled={busy || locked} onclick={()=>media?.show('cover')}>{cover?'Change cover':'+ Add cover'}</button>

  {#if cover}
    <figure><img src={cover.src} alt={cover.alt}/>

      <button type="button" disabled={busy || locked} onclick={()=>media?.show('cover',cover??undefined)}>Edit cover</button>
      <button type="button" disabled={busy || locked} onclick={()=>{studio?.removeCover()}}>Remove cover</button>
      <figcaption>{cover.caption}</figcaption>
    </figure>
  {/if}
</div>
{/if}
    {#each fields as f (f.name)}
      {#if studioEnabled && f.name===body?.name}
        <Studio bind:cover bind:this={studio} {media} value={String(values[f.name]??'')} change={next=>values[f.name]=next}
          label={f.name} id={uid+'-'+f.name} required={f.required} disabled={busy || locked} error={errors[f.name]}/>
      {:else}
        <FieldInput field={f} {values} error={errors[f.name]} {uid} disabled={busy} />
      {/if}
    {/each}
    {/if}
    {#each relations as rf (rf.relation.name)}
      <RelationInput {preview}
        id={uid + '-rel-' + rf.relation.name}
        relation={rf.relation}
        target={live.schema?.collections.find((c) => c.name === rf.relation.target)}
        value={relationValues[rf.relation.name]}
        onchange={(next) => (relationValues[rf.relation.name] = next)}
        error={relationErrors[rf.relation.name]}
        disabled={busy}
      />
    {/each}
  </div>

  {#if invalidCount > 0}
    <Alert flush tone="danger">
      Fix {invalidCount === 1 ? 'the highlighted field' : invalidCount + ' highlighted fields'} and save again.
    </Alert>
  {/if}
  {#each general as g, i (i)}
    <Alert flush tone="danger" testid="form-error">{g}</Alert>
  {/each}

  {#if prose.length}
    <div class="metrics">{words} {words===1?'word':'words'}{#if words>0} · {Math.ceil(words/220)} min read{/if}</div>
  {/if}
  </div>
  {#if studioEnabled && !preview}
    <Media bind:this={media} compact={layout!=='Studio'} disabled={busy || locked}
      insert={(picture,where)=>studio?.insert(picture,where)}/>
    {#if layout==='Live preview'}
      <div class="paper proof"><strong>Reader preview</strong>{@render reader()}</div>
    {/if}
  {/if}
  </div>
  {#if item}
    <details><summary>Entry details</summary><dl class="system">
      <div><dt>Entry ID</dt><dd><code>{item.id}</code></dd></div>
      <div><dt>Created</dt><dd>{formatTimestamp(item.created_at)}</dd></div>
      <div><dt>Updated</dt><dd>{formatTimestamp(item.updated_at)}</dd></div>
    </dl></details>
  {/if}

  <div class="actions">
    <button type="button" onclick={()=>{ if(!dirty || window.confirm('Discard your unsaved changes?')) oncancel(); }} disabled={busy}>{dirty ? 'Discard' : 'Back'}</button>
    {#if item && ondeleted}
      <button type="button" class="danger-outline" onclick={() => (confirmDelete = true)} disabled={busy} data-testid="delete-item">Delete</button>
    {/if}
  </div>
</form>

<ConfirmDialog
  open={confirmDelete}
  title="Delete this item?"
  confirmLabel="Delete item"
  danger
  busy={deleting}
  onconfirm={remove}
  oncancel={() => {
    confirmDelete = false;
    deleteError = null;
  }}
>
  <p>The item <code>{item?.id}</code> will be permanently deleted from <strong>{collection.name}</strong>. This cannot be undone.</p>
  {#if deleteError}<Alert flush tone="danger">{deleteError}</Alert>{/if}
</ConfirmDialog>

<style>
  .cover {position:relative}
  .cover:has(img) > button {position:absolute;right:12px;top:12px;background:var(--surface)}
  .cover figure { margin:0 }
  .cover img { display:block;width:100%;max-height:260px;object-fit:cover;border-radius:14px }
  .cover button { padding:6px 10px;font-size:14px;color:var(--accent);background:transparent;border:none }

  .page-grid { display:grid; gap:18px; grid-template-columns:minmax(0,1fr); align-items:start }
  .paper { min-width:0 }
  .writing .paper { padding:26px }
  .proof { position:sticky; top:86px; max-height:calc(100vh - 110px); overflow:auto }
  .proof > strong { display:block; margin-bottom:22px; color:var(--text-muted); font-size:var(--text-sm) }
  .focus { max-width:850px; margin:auto }
  @container (min-width:750px) {
    .writing:not(.focus) .page-grid { grid-template-columns:minmax(0,1fr) 310px }
    .writing.live .page-grid { grid-template-columns:repeat(2,minmax(0,1fr)) }
  }
  @container (max-width:749px) {
    .proof { position:static; max-height:none }
  }

  form { min-width:0; grid-template-columns:minmax(0,1fr); container-type:inline-size }
  .paper { border:1px solid var(--border); background:var(--surface); border-radius:18px;  box-shadow:var(--shadow) }
  .toolbar,.tabs { display:flex; align-items:center; gap:10px }
  .toolbar { position:sticky; top:0; z-index:2; flex-wrap:wrap; justify-content:space-between; padding:10px 0; background:var(--bg) }
  .toolbar button { display:inline-flex; align-items:center; gap:7px; border-radius:10px }
  .toolbar svg { width:17px; height:17px; fill:none; stroke:currentColor; stroke-width:1.8; stroke-linejoin:round }
  .state::before { content:'✓'; color:var(--ok-fg); margin-right:5px }
  .state.dirty::before { content:'●'; color:var(--warn-fg) }
  .metrics { border-top:1px solid var(--border); padding-top:16px; margin-top:20px; font-size:var(--text-sm); color:var(--text-muted) }
  .paper { padding:clamp(20px,4vw,52px); padding-bottom:24px }
  @container (max-width:380px) { .toolbar svg { display:none } .toolbar button { font-size:.85rem } }

  .tabs { padding:4px; gap:2px; border-radius:12px; background:var(--surface-2) }
  .tabs button { padding:7px 14px; background:transparent; border:0; border-radius:9px; color:var(--text-muted); font-weight:600 }
  .tabs button[aria-pressed=true] { color:var(--accent); background:var(--surface); box-shadow:var(--shadow) }
  .state,summary { font-size:var(--text-sm); color:var(--text-muted) }
  .state { margin-left:auto }
  summary { cursor:pointer; padding:6px 0 }
  article { overflow-wrap:anywhere; max-width:65ch; margin:auto; width:100% }
  .kicker { color:var(--accent); text-transform:uppercase; letter-spacing:.12em; font-weight:700; font-size:12px; margin:0 0 14px }
  h2 { font-size:clamp(1.65rem,3vw,2.35rem); letter-spacing:-.035em }
  .reading { margin-top:20px; line-height:1.75; font-size:1.05rem }
  .reading strong { display:block; font-size:var(--text-sm); color:var(--text-muted) }
  .reading strong::first-letter { text-transform:uppercase }
  .reading p { white-space:pre-wrap; margin:0 }
  .lead { font-size:1.18rem; color:var(--text-muted) }
  @container (max-width:450px) { .state { order:3; width:100% } .tabs button { padding:6px 9px } }

  form {
    display: grid;
    gap: var(--space-4);
  }
  .fields {
    display: grid;
    gap: 22px;
  }
  .system {
    display: grid;
    gap: var(--space-1);
    margin: 0;
    padding: var(--space-3);
    background: var(--surface-2);
    border-radius: var(--radius-2);
    font-size: var(--text-sm);
  }
  .system div {
    display: flex;
    gap: var(--space-3);
    flex-wrap: wrap;
  }
  .system dt {
    color: var(--text-muted);
    min-width: 4.5rem;
  }
  .system dd {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .danger-outline {
    margin-left: auto;
    color: var(--danger-fg);
    border-color: var(--danger-fg);
  }
.paper-head {display:flex;align-items:center;gap:12px;color:var(--text-muted);font-size:var(--text-sm);margin-bottom:22px;flex-wrap:wrap}
.paper-head strong,.paper-head span {text-transform:capitalize;overflow-wrap:anywhere}
.paper-head span {color:var(--accent);background:var(--selected);padding:4px 12px;border-radius:99px}
.paper-head small {margin-left:auto}
form .toolbar {background:var(--surface);padding:10px 14px;border-radius:18px;border:1px solid var(--border-soft);box-shadow:var(--shadow);margin-bottom:16px}
form .toolbar button.primary {border-radius:99px}
form .paper {border-color:var(--border-soft);border-radius:22px}
form .state {margin-left:auto}
.paper .fields :global(input:not([type=checkbox],[type=radio],[type=color],[type=range])),.paper .fields :global(textarea){border-radius:12px;border-color:var(--border-soft);background:var(--surface-2)}
.paper .fields :global(input:focus),.paper .fields :global(textarea:focus){background:var(--surface)}
.paper-head span{font-weight:600}
form .toolbar{gap:8px}
</style>
