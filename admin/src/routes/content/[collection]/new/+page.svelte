<script lang="ts">
  import { displayNameOf } from '#lib/collection-name.ts';
  import Icon from '#lib/components/Icon.svelte';
  import Alert from '#lib/components/kit/Alert.svelte';
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import ItemForm from '#lib/components/ItemForm.svelte';
  import { flash } from '#lib/stores/flash.ts';
  import { live } from '#lib/stores/live.svelte.ts';

  const name = $derived(page.params.collection ?? '');
  const collection = $derived(live.schema?.collections.find((c) => c.name === name));
  const label = $derived(displayNameOf(name, live.schema?.collections));
</script>

<svelte:head>
  <title>New {label} item · Contentera admin</title>
</svelte:head>

<nav class="crumbs" aria-label="Breadcrumb">
  <a class="back" href="/content/{name}"><Icon name="chevron-left" size={16} />{label}</a>
</nav>
<h1>New entry</h1>

{#if collection}
  <ItemForm
    {collection}
    onsaved={(item) => {
      flash.markCreated(item.id);
      void goto(`/content/${name}/${item.id}`);
    }}
    oncancel={() => goto(`/content/${name}`)}
  />
{:else if live.schema}
  <Alert tone="danger">There is no collection called <code>{name}</code>.</Alert>
{:else}
  <p class="muted" role="status">Loading…</p>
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
