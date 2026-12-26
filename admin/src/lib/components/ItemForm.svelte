<script lang="ts">
  import { displayName } from '#lib/collection-name.ts';
  import Icon from './Icon.svelte';
  import Studio from '#lib/studio/Studio.svelte';
  import Media from '#lib/studio/Media.svelte';
  import Reading from '#lib/studio/Reading.svelte';
  import { isRich, plain, type Picture } from '#lib/studio/content.ts';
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

  import Workspace from '../agent/Workspace.svelte';
  import { guard, writer, type Focus } from '../agent/workspace';
  function writingTargets(): Focus[] {
    const result: Focus[] = [];
    for (const f of fields) {
      const name = f.name,
        element = document.getElementById(uid + '-' + name);
      if (
        !element ||
        ![
          'title',
          'slug',
          'summary',
          'description',
          'search_description',
          'meta_description',
          'body',
          'story',
          'content'
        ].includes(name)
      )
        continue;
      const passage = studioEnabled && body?.name === name ? studio?.passage() : undefined;
      const native =
        element instanceof HTMLInputElement || element instanceof HTMLTextAreaElement ? element : null;
      if (!passage && (!native || native.disabled || native.readOnly)) continue;
      const old = String(values[name] ?? ''),
        start = native?.selectionStart ?? 0,
        end = native?.selectionEnd ?? 0;
      const before = passage?.text ?? (end > start ? old.slice(start, end) : old);
      const label = passage?.label ?? (end > start ? 'Selection' : name.replaceAll('_', ' '));
      result.push({
        key: name,
        label,
        element,
        before,
        hints: name === 'slug' ? ['Create a short slug'] : ['Make it clearer', 'Shorten', 'Warm tone'],
        generate: writer(label, before, String(values.title ?? '')),
        apply(next) {
          guard(!busy && !locked && element.isConnected && String(values[name] ?? '') === old);
          if (passage) return passage.apply(next);
          const replacement = end > start ? old.slice(0, start) + next + old.slice(end) : next;
          if (native && native.maxLength > 0 && replacement.length > native.maxLength)
            throw Error('Shorten this suggestion to ' + native.maxLength + ' characters.');
          const issue = validateValues([f], { [name]: replacement })[name];
          if (issue) throw Error(issue);
          values[name] = replacement;
          return () => {
            guard(!busy && !locked && values[name] === replacement);
            values[name] = old;
          };
        }
      });
    }
    return result;
  }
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

  const buttonClass =
    'inline-flex min-h-9.5 items-center gap-2 rounded-[9px] border-0 bg-transparent px-3.5 py-0 aria-pressed:bg-panel aria-pressed:text-link aria-pressed:shadow-tab @max-[450px]:px-2.25 @max-[450px]:py-1.5 @max-[380px]:[&_svg]:hidden';
  const buttonClass2 = 'inline-flex items-center gap-2 @max-[380px]:[&_svg]:hidden';
</script>

{#snippet reader()}
      <article class="m-auto w-full max-w-prose wrap-anywhere" aria-label="Entry preview">
        <p class="mx-0 mt-0 mb-3.5 text-sm font-semibold text-link">{displayName(collection)}</p>
        <h2 class="text-[length:clamp(1.65rem,3vw,2.35rem)] tracking-heading">{(headline && values[headline]) || 'Untitled entry'}</h2>
        {#each fields as f (f.name)}
          {@const value = values[f.name]}
          {#if f.name !== headline && value !== '' && value !== undefined}
            <div class="mt-5 text-[1.05rem] leading-[1.75] [&.lead]:text-[1.18rem] [&.lead]:text-muted" class:lead={f.name==='summary'}>
              {#if !['summary','story','body'].includes(f.name)}<strong class="block text-sm text-muted first-letter:uppercase">{f.name.replaceAll('_',' ')}</strong>{/if}
              {#if isRich(value)}<Reading {value}/>{:else}<p class="m-0 whitespace-pre-wrap">{display(value,f.kind)}</p>{/if}
            </div>
          {/if}
        {/each}
        {#if !fields.some(f=>values[f.name] !== '' && values[f.name] !== undefined)}
          <p class="text-muted">Start writing in Edit to see your entry here.</p>
        {/if}
      </article>
{/snippet}

<form class="@container grid min-w-0 grid-cols-1 gap-4 [&.focus]:m-auto [&.focus]:max-w-212.5" class:writing={studioEnabled && !preview} class:focus={studioEnabled && layout==='Focus' && !preview}
  class:live={studioEnabled && layout==='Live preview' && !preview} onsubmit={submit} novalidate data-testid="item-form" aria-label={mode === 'create' ? `New ${displayName(collection)} item` : `Edit ${displayName(collection)} item`}>
  <div class="sticky top-0 z-2 mb-4 flex flex-wrap items-center justify-between gap-2 rounded-lg bg-panel px-3 py-2 shadow-card">
    <div class="tabs flex items-center gap-1 rounded-md bg-page p-0.75" role="group" aria-label="Entry view">
      <button class={buttonClass} type="button" aria-pressed={!preview} onclick={()=>preview=false}><Icon name="edit" size={18} />Edit</button>
      <button class={buttonClass} type="button" aria-pressed={preview} onclick={()=>preview=true}><Icon name="eye" size={18} />Preview</button>
    </div>
    {#if studioEnabled && !preview}
      <select aria-label="Writing mode" bind:value={layout}>
        <option>Studio</option><option>Focus</option><option>Live preview</option>
      </select>
      <button class={buttonClass2} type="button" disabled={busy || locked} onclick={()=>media?.show()}>Media</button>
    {/if}
    <span class="ml-auto text-sm text-muted before:mr-1.25 before:text-ok-fg before:content-['✓'] @max-[450px]:order-3 @max-[450px]:w-full [&.dirty]:before:text-warn-fg [&.dirty]:before:content-['●']" class:dirty role="status">{dirty ? 'Unsaved changes' : item ? 'Saved' : 'New entry'}</span>
    <button type="submit" class={['primary', buttonClass2]} disabled={busy || (mode === 'update' && !dirty)} data-testid="save-item">
      {busy ? 'Saving…' : mode === 'create' ? (collection.workflow === 'draft_publish' ? 'Save draft' : 'Create entry') : collection.workflow === 'draft_publish' && item?.status==='draft' ? 'Save draft' : 'Save changes'}
    </button>
  </div>
  <div class="grid grid-cols-1 items-start gap-4.5 @min-[750px]:[.writing.live_&]:grid-cols-2! @min-[750px]:[.writing:not(.focus)_&]:grid-cols-[minmax(0,1fr)_310px]">
  <div class="min-w-0 rounded-lg bg-panel px-[clamp(20px,4vw,52px)] pt-[clamp(20px,4vw,52px)] pb-6 shadow-card [.writing_&]:p-6.5">
    <div class="mb-5.5 flex flex-wrap items-center gap-3 text-sm text-muted">
      <strong class="wrap-anywhere">{displayName(collection)}</strong>
      {#if item?.status && collection.workflow==='draft_publish'}<span class="rounded-[24px] bg-selected px-2.5 py-1.25 text-xs font-label wrap-anywhere text-link capitalize">{item.status}</span>{/if}
      {#if studioEnabled && words>0}<small class="ml-auto">{Math.ceil(words/220)} min read</small>{/if}
    </div>
  {#if fields.length === 0 && relations.length === 0}
    <p class="text-muted">This collection has no fields yet.</p>
  {/if}

  <div class="grid gap-5.5">
    {#if preview}
      {@render reader()}
    {:else}
    {#if studioEnabled}
<div class="cover relative">    <button class="border-0 bg-transparent text-link [.cover:has(img)>&]:absolute [.cover:has(img)>&]:top-3 [.cover:has(img)>&]:right-3 [.cover:has(img)>&]:bg-panel" type="button" disabled={busy || locked} onclick={()=>media?.show('cover')}>{cover?'Change cover':'+ Add cover'}</button>

  {#if cover}
    <figure class="m-0"><img class="block max-h-65 w-full rounded-md object-cover" src={cover.src} alt={cover.alt}/>

      <button class="border-0 bg-transparent text-link" type="button" disabled={busy || locked} onclick={()=>media?.show('cover',cover??undefined)}>Edit cover</button>
      <button class="border-0 bg-transparent text-link" type="button" disabled={busy || locked} onclick={()=>{studio?.removeCover()}}>Remove cover</button>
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
    <div class="mt-5 border-t border-line pt-4 text-sm text-muted">{words} {words===1?'word':'words'}{#if words>0} · {Math.ceil(words/220)} min read{/if}</div>
  {/if}
  </div>
  {#if studioEnabled && !preview}
    <Media bind:this={media} compact={layout!=='Studio'} disabled={busy || locked}
      insert={(picture,where)=>studio?.insert(picture,where)}/>
    {#if layout==='Live preview'}
      <div class="sticky top-21.5 max-h-[calc(100vh_-_110px)] min-w-0 overflow-auto rounded-lg bg-panel px-[clamp(20px,4vw,52px)] pt-[clamp(20px,4vw,52px)] pb-6 shadow-card @max-[749px]:static @max-[749px]:max-h-none [.writing_&]:p-6.5"><strong class="mb-5.5 block text-sm text-muted">Reader preview</strong>{@render reader()}</div>
    {/if}
  {/if}
  </div>
  {#if item}
    <details><summary class="cursor-pointer px-0 py-1.5 text-sm text-muted">Entry details</summary><dl class="m-0 grid gap-1 rounded-md bg-page p-3 text-sm">
      <div class="flex flex-wrap gap-3"><dt class="min-w-18 text-muted">Entry ID</dt><dd class="m-0 wrap-anywhere"><code>{item.id}</code></dd></div>
      <div class="flex flex-wrap gap-3"><dt class="min-w-18 text-muted">Created</dt><dd class="m-0 wrap-anywhere">{formatTimestamp(item.created_at)}</dd></div>
      <div class="flex flex-wrap gap-3"><dt class="min-w-18 text-muted">Updated</dt><dd class="m-0 wrap-anywhere">{formatTimestamp(item.updated_at)}</dd></div>
    </dl></details>
  {/if}

  <div class="actions mb-20">
    <button type="button" onclick={()=>{ if(!dirty || window.confirm('Discard your unsaved changes?')) oncancel(); }} disabled={busy}>{dirty ? 'Discard' : 'Back'}</button>
    {#if item && ondeleted}
      <button type="button" class="ml-auto border-line text-danger-fg" onclick={() => (confirmDelete = true)} disabled={busy} data-testid="delete-item">Delete</button>
    {/if}
  </div>
</form>
{#if !preview&&!locked&&fields.some(f=>f.name==='title')}
  <Workspace targets={writingTargets} checks={fields.filter(f=>f.required&&!String(values[f.name]??'').trim()&&['title','slug','summary','body','story','content','description','meta_description','search_description'].includes(f.name)).map(f=>f.name)}/>
{/if}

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
  <p>The item <code>{item?.id}</code> will be permanently deleted from <strong>{displayName(collection)}</strong>. This cannot be undone.</p>
  {#if deleteError}<Alert flush tone="danger">{deleteError}</Alert>{/if}
</ConfirmDialog>
