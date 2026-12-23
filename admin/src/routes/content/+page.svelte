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
  <p class="muted" role="status">Loading collections…</p>
{:else if live.schema.collections.length > 0 && shown.length === 0}
  <p class="muted">All collections are hidden from the Content menu. An administrator can show them again in the Data model.</p>
{:else if live.schema.collections.length === 0}
  <div class="card">
    <p>There are no collections yet.</p>
    {#if auth.isAdmin}
      <p><a href="/collections/new">Create the first collection</a> to start adding content.</p>
    {:else}
      <p class="muted">Ask an administrator to create one.</p>
    {/if}
  </div>
{:else}
  <ul class="cards" data-testid="collection-cards">
    {#each shown as c (c.name)}
      <li class="card">
        <h2><a href="/content/{c.name}">{displayName(c)}</a></h2>
        <p class="muted">{c.fields.length} {c.fields.length === 1 ? 'field' : 'fields'}</p>
        <p class="actions">
          <a class="button small" href="/content/{c.name}">Browse items</a>
          <a class="button small" href="/content/{c.name}/new">New item</a>
        </p>
      </li>
    {/each}
  </ul>
{/if}

<style>
  .cards {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(15rem, 1fr));
    gap: var(--panel-gap);
  }
  .card h2 {
    margin: 0 0 var(--space-1);
  }
  .card h2 a {
    color: var(--text);
    text-decoration: none;
  }
  .card h2 a:hover {
    color: var(--link);
  }
  .card p {
    margin: 0 0 var(--space-3);
  }
</style>
