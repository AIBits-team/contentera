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
  <title>New entry · {label} · Contentera admin</title>
</svelte:head>

<nav class="mb-2 flex flex-wrap items-center justify-between gap-3 text-sm text-muted" aria-label="Breadcrumb">
  <a class="back first:font-semibold" href="/content/{name}"><Icon name="chevron-left" size={16} />{label}</a>
</nav>
<h1 class="absolute size-px overflow-hidden [clip-path:inset(50%)]">New entry</h1>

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
  <p class="text-muted" role="status">Loading…</p>
{/if}
