<script lang="ts">
  import FlexSettings from '#lib/components/FlexSettings.svelte';
  import PromoteField from '#lib/components/PromoteField.svelte';
  import RelationSettings from '#lib/components/RelationSettings.svelte';
  import WorkflowSettings from '#lib/components/WorkflowSettings.svelte';
  import { Alert, Button, DataTable, EmptyState, PageHeader, Spinner, type Column } from '#lib/components/kit/index.ts';
  import type { Collection } from '#lib/api/index.ts';
  import {
    canPromoteField,
    flexSummary,
    hasFlexPart,
    modeLabel,
    modeOf,
    storageLabel,
    storageOf
  } from '#lib/collection-mode.ts';
  import { auth } from '#lib/stores/auth.svelte.ts';
  import { live } from '#lib/stores/live.svelte.ts';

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

  /** A hybrid collection also shows where the values of each field live (ADR-023). */
  const columnsOf = (col: Collection): Column[] =>
    modeOf(col) === 'hybrid' ? [...columns, { key: 'storage', label: 'Storage' }] : columns;
</script>

<svelte:head>
  <title>Data model · Contentera admin</title>
</svelte:head>

<PageHeader title="Data model">
  {#snippet actions()}
    {#if auth.isAdmin}<Button href="/collections/new" variant="primary">New collection</Button>{/if}
  {/snippet}
</PageHeader>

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
  <div class="list">
    {#each live.schema.collections as col (col.name)}
      <section class="card" data-testid="collection" aria-labelledby="col-{col.name}">
        <div class="col-head">
          <div class="col-title">
            <h2 id="col-{col.name}"><code>{col.name}</code></h2>
            <span class="tag" data-testid="mode">{modeLabel(col.mode)}</span>
          </div>
          <a href="/content/{col.name}">Browse items</a>
        </div>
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
        <DataTable caption="Fields of {col.name}" columns={columnsOf(col)} rows={col.fields} rowKey={(f) => f.name}>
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
            {:else}{f.default === null || f.default === undefined ? '–' : JSON.stringify(f.default)}{/if}
          {/snippet}
        </DataTable>
        {#if auth.isAdmin && modeOf(col) === 'typed'}
          <RelationSettings collection={col} collections={live.schema.collections} />
        {/if}
      </section>
    {/each}
  </div>
{/if}

<style>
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
    gap: var(--space-4);
  }
</style>
