<script lang="ts">
  import { displayName, inMenu } from '#lib/collection-name.ts';
  import PageHeader from '#lib/components/kit/PageHeader.svelte';
  import Alert from '#lib/components/kit/Alert.svelte';
  import { auth } from '#lib/stores/auth.svelte.ts';
  import { live } from '#lib/stores/live.svelte.ts';

  const shown = $derived((live.schema?.collections ?? []).filter(inMenu));
</script>

<svelte:head>
  <title>Content · Contentera admin</title>
</svelte:head>

<PageHeader title="Content">
  {#snippet actions()}
    {#if auth.isAdmin}<a class="button primary" href="/collections/new">New collection</a>{/if}
  {/snippet}
</PageHeader>

{#if live.schemaError}
  <Alert tone="danger">Could not load the schema: {live.schemaError}</Alert>
{:else if !live.schema}
  <p class="text-muted" role="status">Loading collections…</p>
{:else if live.schema.collections.length > 0 && shown.length === 0}
  <p class="text-muted">All collections are hidden from the Content menu. An administrator can show them again in the Data model.</p>
{:else if live.schema.collections.length === 0}
  <div class="card">
    <p class="mx-0 mt-0 mb-3">There are no collections yet.</p>
    {#if auth.isAdmin}
      <p class="mx-0 mt-0 mb-3"><a href="/collections/new">Create the first collection</a> to start adding content.</p>
    {:else}
      <p class="mx-0 mt-0 mb-3 text-muted">Ask an administrator to create one.</p>
    {/if}
  </div>
{:else}
  <ul class="m-0 grid list-none grid-cols-[repeat(auto-fill,minmax(15rem,1fr))] gap-5 p-0" data-testid="collection-cards">
    {#each shown as c (c.name)}
      <li class="card">
        <h2 class="mx-0 mt-0 mb-1"><a class="text-fg no-underline hover:text-link" href="/content/{c.name}">{displayName(c)}</a></h2>
        <p class="mx-0 mt-0 mb-3 text-muted">{c.fields.length} {c.fields.length === 1 ? 'field' : 'fields'}</p>
        <p class="actions mx-0 mt-0 mb-3">
          <a class="button small" href="/content/{c.name}">Browse items</a>
          <a class="button small" href="/content/{c.name}/new">New item</a>
        </p>
      </li>
    {/each}
  </ul>
{/if}
