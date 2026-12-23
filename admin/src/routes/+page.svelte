<script lang="ts">
  import Icon from '#lib/components/Icon.svelte';
  import { displayName, inMenu } from '#lib/collection-name.ts';
  import CollectionEditor from '#lib/components/CollectionEditor.svelte';
  import FieldEditor from '#lib/components/FieldEditor.svelte';
  import { tick } from 'svelte';
  import RelationshipMap from '#lib/components/RelationshipMap.svelte';
  import FlexSettings from '#lib/components/FlexSettings.svelte';
  import PromoteField from '#lib/components/PromoteField.svelte';
  import RelationSettings from '#lib/components/RelationSettings.svelte';
  import WorkflowSettings from '#lib/components/WorkflowSettings.svelte';
  import { Alert, Button, DataTable, EmptyState, PageHeader, Spinner, type Column } from '#lib/components/kit/index.ts';
  import type { Collection, Field } from '#lib/api/index.ts';
  import {
    canPromoteField,
    flexSummary,
    hasFlexPart,
    modeLabel,
    modeOf,
    storageLabel,
    storageOf
  } from '#lib/collection-mode.ts';
  import { FIELD_TYPE_LABELS, isManagedField } from '#lib/field-edit.ts';
  import { auth } from '#lib/stores/auth.svelte.ts';
  import { live } from '#lib/stores/live.svelte.ts';

  /** The open editor: a field of the collection, a new field, or the collection itself. */
  let editing = $state.raw<{ collection: Collection; field?: Field; whole?: boolean }>();
  const stopEditing = () => (editing = undefined);

  let technical = $state(false);
  let term = $state('');
  let mapping = $state(false);
  let focus = $state('');
  let editor = $state<RelationSettings>();
  const matches = $derived((live.schema?.collections ?? []).filter(c =>
    [c.name, displayName(c), ...c.fields.map(f=>f.name)].some(n=>n.toLowerCase().includes(term.trim().toLowerCase()))));
  const typed = $derived(live.schema?.collections.filter(c => modeOf(c) === 'typed') ?? []);
  const current = $derived(typed.find(c => c.name === focus) ?? typed.find(c => c.relations?.length) ?? typed[0]);
  async function connect(source: string, target: string) {
    focus = source;
    await tick();
    editor?.openAdd(target);
  }

  /** The many-to-one whose key field this is, if any (ADR-019: the field is managed). */
  const keyOwner = (col: Collection, field: string) =>
    (col.relations ?? []).find((r) => r.kind === 'many_to_one' && `${r.name}_id` === field);

  const columns: Column[] = [
    { key: 'name', label: 'Field' },
    { key: 'type', label: 'Type' },
    { key: 'nullable', label: 'Nullable' },
    { key: 'unique', label: 'Unique' },
    { key: 'default', label: 'Default' }
  ];
  const actions: Column = { key: 'actions', label: 'Actions', hideLabel: true };

  /** A hybrid collection also shows where the values of each field live (ADR-023). */
  const columnsOf = (col: Collection): Column[] => [
    ...columns,
    ...(modeOf(col) === 'hybrid' ? [{ key: 'storage', label: 'Storage' }] : []),
    ...(auth.isAdmin ? [actions] : [])
  ];
</script>

<svelte:head>
  <title>Data model · Contentera admin</title>
</svelte:head>

<PageHeader title="Data model" description="Change your collections and their fields, or map how your content connects.">
  {#snippet actions()}
    {#if auth.isAdmin}<Button href="/collections/new" variant="primary">New collection</Button>{/if}
  {/snippet}
</PageHeader>

{#snippet editField(collection: Collection, field: Field)}
  {#if auth.isAdmin && !isManagedField(collection, field.name)}
    <Button size="sm" aria-label="Edit {field.name}" onclick={() => (editing = { collection, field })}>Edit</Button>
  {/if}
{/snippet}

{#if editing && auth.isAdmin}
  {#if editing.whole}<CollectionEditor collection={editing.collection} close={stopEditing} />
  {:else}<FieldEditor collection={editing.collection} field={editing.field} close={stopEditing} />{/if}
{/if}
{#if live.schemaError}
  <Alert tone="danger">Could not load schema: {live.schemaError}</Alert>
{/if}

{#if !live.schema}
  {#if !live.schemaError}<Spinner label="Loading schema" />{/if}
{:else if live.schema.collections.length === 0}
  <EmptyState title="No collections yet" description="A collection is a content type, such as articles or products.">
    {#snippet action()}
      {#if auth.isAdmin}<Button href="/collections/new" variant="primary">Create the first one</Button>{/if}
    {/snippet}
  </EmptyState>
{:else}
  <div class="views">
    <button aria-pressed={!mapping} onclick={() => mapping = false}>Collections ({live.schema.collections.length})</button>
    <button aria-pressed={mapping} onclick={() => mapping = true}>Relationship map</button>
  </div>
  {#if mapping}
    {#if current}
      <section class="card">
        <label>Show connections from
          <select value={current.name} onchange={e => focus = e.currentTarget.value}>
            {#each typed as c (c.name)}<option value={c.name}>{c.name}</option>{/each}
          </select>
        </label>
        {#key current.name}
          <RelationshipMap collections={typed} source={current.name} links={current.relations ?? []}
            focusCollection={name => focus = name} connect={auth.isAdmin ? connect : undefined}/>
          {#if auth.isAdmin}
            <RelationSettings bind:this={editor} collection={current} collections={live.schema.collections} />
          {/if}
        {/key}
      </section>
    {:else}<p>Connections need typed collections.</p>{/if}
  {:else}
  <div class="model-tools">
  <input class="lookup" type="search" placeholder="Find a collection or field…" aria-label="Find a collection or field" bind:value={term} />
  <label><input type="checkbox" bind:checked={technical}/> Show technical details</label>
  </div>
  {#if !matches.length}<p role="status">No matching collections. <button onclick={()=>term=""}>Clear search</button></p>{/if}
  <div class="list">
    {#each matches as col (col.name)}
      <section class="card" data-testid="collection" aria-labelledby="col-{col.name}">
        <div class="col-head">
          <div class="col-title">
            <h2 id="col-{col.name}">{displayName(col)}</h2>
            <small><code>{col.name}</code> · {col.fields.length} {col.fields.length===1?'field':'fields'} · {col.relations?.length??0} connected</small>
            <span class="tag" data-testid="mode">{modeLabel(col.mode)}</span>
            {#if !inMenu(col)}<span class="tag" data-testid="hidden">Hidden from menu</span>{/if}
          </div>
          <div class="field-actions">
            <a href="/content/{col.name}">Browse items</a>
            {#if auth.isAdmin}
              <Button aria-label="Edit collection {displayName(col)}" onclick={() => (editing = { collection: col, whole: true })}>Edit collection</Button>
              <Button variant="primary" onclick={() => (editing = { collection: col })}><Icon name="add" size={16} />Add field</Button>
            {/if}
          </div>
        </div>
        {#if col.description}<p class="muted">{col.description}</p>{/if}
        {#if hasFlexPart(col.mode)}<p class="muted" data-testid="flex-summary">{flexSummary(col)}</p>{/if}
        {#if auth.isAdmin}
          {#key JSON.stringify([col.id, col.name, col.workflow])}
            <WorkflowSettings collection={col} />
          {/key}
          {#if hasFlexPart(col.mode)}
            {#key JSON.stringify([col.id, col.name, col.mode, col.infer_attributes, col.max_attributes])}
              <FlexSettings collection={col} />
            {/key}
          {/if}
        {/if}
        {#if !technical && modeOf(col)==='typed'}
          <ul aria-label="Fields of {displayName(col)}" class="field-list">
            {#each col.fields as f (f.name)}
              {@const owner=keyOwner(col,f.name)}
              <li>
                <strong>{f.name.replaceAll('_',' ')}</strong>
                <span>{FIELD_TYPE_LABELS[f.type] ?? f.type}</span>
                {#if owner}<small>key of {owner.name}</small>{/if}
                {#if f.unique}<small>Unique</small>{/if}
                {#if !f.nullable && f.default==null}<small>Required</small>{/if}
                {#if !owner && isManagedField(col, f.name)}<small>Set by workflow</small>{/if}
                {@render editField(col, f)}
              </li>
            {/each}
          </ul>
        {:else}
        <DataTable caption="Fields of {displayName(col)}" columns={columnsOf(col)} rows={col.fields} rowKey={(f) => f.name}>
          {#snippet cell(f, c)}
            {#if c.key === 'name'}
              {@const owner = keyOwner(col, f.name)}
              <code>{f.name}</code>
              {#if owner}<span class="tag">key of {owner.name}</span>{/if}
            {:else if c.key === 'type'}{f.type}
            {:else if c.key === 'nullable'}{f.nullable ? 'yes' : 'no'}
            {:else if c.key === 'unique'}{f.unique ? 'yes' : 'no'}
            {:else if c.key === 'storage'}
              {storageLabel(storageOf(f))}
              {#if auth.isAdmin && canPromoteField(col, f)}<PromoteField collection={col} field={f} />{/if}
            {:else if c.key === 'actions'}{@render editField(col, f)}
            {:else}{f.default === null || f.default === undefined ? '–' : JSON.stringify(f.default)}{/if}
          {/snippet}
        </DataTable>
        {/if}
        {#if auth.isAdmin && modeOf(col) === 'typed'}
          <RelationSettings collection={col} collections={live.schema.collections} />
        {/if}
      </section>
    {/each}
  </div>
  {/if}
{/if}

<style>
  .views { display:flex; flex-wrap:wrap; gap:8px; margin-bottom:16px }
  .views [aria-pressed=true] { color:var(--link); font-weight:600 }
  .card label { display:block; margin-bottom:16px }
  .col-head {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
    gap: var(--space-3);
  }
  .col-title {
    display: flex;
    align-items: baseline;
    gap: var(--space-2);
  }
  .list {
    display: grid;
    gap: var(--panel-gap);
  }
.lookup {width:min(100%,32rem);margin-bottom:var(--space-4)}
  .views {background:var(--surface-2); width:fit-content; padding:3px;border-radius:var(--radius-2);background:var(--surface)}
  .views button {min-height:38px;border:none;border-radius:9px;background:transparent}
  .views button[aria-pressed=true] {background:var(--selected)}
  .list .card {min-width:0}
  .col-head,.col-title {flex-wrap:wrap;overflow-wrap:anywhere}
  .col-title h2::first-letter {text-transform:uppercase}
  .col-title small {color:var(--text-muted)}
  .col-head a:not(.button) {font-size:var(--text-control);font-weight:500;text-decoration:none}
.model-tools {display:flex;flex-wrap:wrap;align-items:baseline;gap:12px;margin-bottom:8px}
.model-tools label {font-size:var(--text-sm)}
.field-list {list-style:none;padding:0;display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,245px),1fr));gap:10px}
.field-list li {display:flex;align-items:center;flex-wrap:wrap;gap:8px;padding:16px;background:var(--surface-2);border-radius:var(--radius-2);overflow-wrap:anywhere;font-size:var(--text-sm)}
.field-list strong {width:100%;font-size:var(--text-md);font-weight:var(--weight-medium)}
.field-list strong::first-letter {text-transform:uppercase}
.field-list li :global(button) {margin-left:auto}
.field-list span {color:var(--text-muted)}
.field-list small {background:var(--surface);color:var(--link);padding:4px 9px;border-radius:24px;font-size:var(--text-xs);font-weight:var(--weight-medium)}
.field-actions{display:flex;gap:16px;align-items:center;flex-wrap:wrap}
</style>
