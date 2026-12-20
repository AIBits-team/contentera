<script lang="ts">
  import { onMount } from 'svelte';
  import { api, describeError, type Item, type PlanStep } from '#lib/api/index.ts';
  import { auth } from '#lib/stores/auth.svelte.ts';
  import { live } from '#lib/stores/live.svelte.ts';
  import { requiresConfirmation } from '#lib/plan.ts';
  import PlanView from '#lib/components/PlanView.svelte';
  import { collection, schema, starter, makePage } from '#lib/website/site.ts';
  import { loadSite, type Loaded } from '#lib/website/storage.ts';
  import Generator from '#lib/website/Generator.svelte';
  import type { Site } from '#lib/website/site.ts';
  import Studio from '#lib/website/Studio.svelte';
  let generated = $state.raw<Site | null>(null);
  let busy = $state(true),
    error = $state(''),
    ready = $state(false),
    editing = $state(false),
    name = $state('My website'),
    sample = $state(true);
  let sites = $state<Item[]>([]),
    loaded = $state.raw<Loaded | null>(null),
    plan = $state<PlanStep[] | null>(null),
    offset = $state(0);
  async function run(task: () => Promise<void>) {
    busy = true;
    error = '';
    try {
      await task();
    } catch (e) {
      error = e instanceof Error ? e.message : describeError(e);
    } finally {
      busy = false;
    }
  }
  async function list() {
    const c = (await api.getSchema()).collections.find((c) => c.name === collection);
    ready = false;
    if (!c) return;
    if (
      c.workflow !== 'draft_publish' ||
      !schema.fields.every((f) => c.fields.some((v) => v.name === f.name && v.type === f.type))
    )
      throw new Error(
        'studio_sites requires draft publishing and the name and document fields. Check schema and permissions.'
      );
    ready = true;
    sites = (
      await api.listItems(collection, {
        fields: ['id', 'name', 'status'],
        limit: 21,
        offset,
        sort: ['-updated_at']
      })
    ).data;
  }
  onMount(() => {
    void run(list);
  });
  function setup() {
    void run(async () => {
      if (!plan) {
        plan = (await api.createCollection(schema, { dryRun: true })).plan;
        return;
      }
      await api.createCollection(schema, { confirm: requiresConfirmation(plan) });
      plan = null;
      await live.refresh();
      await list();
    });
  }
  function open(id: string) {
    void run(async () => {
      loaded = await loadSite(id);
      editing = true;
    });
  }
</script>

<svelte:head><title>Website Studio · Contentera</title></svelte:head>
{#if editing}
  <Studio
    initial={loaded}
    initialSite={loaded?.site ??
      generated ??
      (sample ? starter() : { version: 2, pages: [makePage('Home', '/', 0)] })}
    name={loaded?.name ?? name.trim()}
    close={() => {
      editing = false;
      loaded = null;
      generated = null;
      offset = 0;
      void run(list);
    }}
  />
{:else}
  <div class="start">
    <a href="/home">← Contentera</a>
    <h1>Website Studio</h1>
    <p>Plan visitor journeys, design pages and review a site before it goes live.</p>
    {#if error}<p role="alert">{error}</p>
      <button onclick={() => run(list)}>Retry</button>{/if}
    {#if busy}<p role="status">Loading websites…</p>
    {:else if ready}
      <Generator
        open={(site, title) => {
          generated = site;
          name = title;
          editing = true;
        }}
      />
      <div class="card">
        <h2>Start manually</h2>
        <label>Site name<input maxlength="64" bind:value={name} /></label>
        <label>
          Start with<select bind:value={sample}>
            <option value={true}>Kyoto travel guide · 5 pages</option><option value={false}>One page</option>
          </select>
        </label>
        <button class="primary" disabled={!name.trim()} onclick={() => (editing = true)}>
          Open storyboard
        </button>
      </div>
      <h2>Saved websites</h2>
      {#each sites.slice(0, 20) as site, k (k)}
        <button class="entry" onclick={() => open(site.id)}>{site.name}<small>{site.status} →</small></button>
      {:else}<p>No saved websites here yet.</p>{/each}
      {#if offset}<button
          onclick={() => {
            offset -= 20;
            void run(list);
          }}
        >
          Previous
        </button>{/if}
      {#if sites.length > 20}<button
          onclick={() => {
            offset += 20;
            void run(list);
          }}
        >
          Next
        </button>{/if}
    {:else if !error}
      {#if auth.isAdmin}
        <div class="card">
          <h2>Enable Website Studio</h2>
          <p>
            This creates a collection named studio_sites. Each website is a single versioned item. Public
            access stays under your role settings.
          </p>
          {#if plan}<PlanView {plan} />{/if}
          <button class="primary" onclick={setup}>
            {plan ? 'Create website collection' : 'Preview setup'}
          </button>
        </div>
      {:else}<p>Ask your administrator to enable Website Studio and grant access to studio_sites.</p>{/if}
    {/if}
  </div>
{/if}

<style>
  .start:has(:global(.wizard.planning)) > :global(.wizard) ~ :global(*) {
    display: none;
  }
  .start {
    max-width: 820px;
    margin: 5vh auto;
    padding: 24px;
  }
  .entry {
    display: flex;
    justify-content: space-between;
    align-items: center;
    width: 100%;
    margin-block: 9px;
    overflow-wrap: anywhere;
  }
  .card {
    margin-block: 24px;
    gap: 16px;
    padding: 28px;
    border-radius: 18px;
  }
</style>
