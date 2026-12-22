<script lang="ts">
  import Icon from '#lib/components/Icon.svelte';
  import { onMount } from 'svelte';
  import { api, describeError, type Item, type PlanStep } from '#lib/api/index.ts';
  import { auth } from '#lib/stores/auth.svelte.ts';
  import { live } from '#lib/stores/live.svelte.ts';
  import { requiresConfirmation } from '#lib/plan.ts';
  import PlanView from '#lib/components/PlanView.svelte';
  import { collection, schema, starter, makePage } from '#lib/website/site.ts';
  import { loadSite, type Loaded } from '#lib/website/storage.ts';
  import ThemeToggle from '#lib/components/kit/ThemeToggle.svelte';
  import { parseSite } from '#lib/website/site.ts';
  import '#lib/website/webfonts.ts';
  import { upgrade } from '#lib/website/upgrade.ts';
  import Page from '#lib/website/Page.svelte';
  let manual = $state(false);
  import Dialog from '#lib/components/kit/Dialog.svelte';
  let filter = $state('');
  function cover(item: Item) {
    try {
      return parseSite(item.document);
    } catch {
      return null;
    }
  }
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
        fields: ['id', 'name', 'status', 'document'],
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
      upgrade(sample ? starter() : { version: 2, pages: [makePage('Home', '/', 0)] }, name)}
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
  <header><a href="/home"><Icon name="chevron-left" size={18} />Contentera</a><strong>Website Studio</strong><ThemeToggle /></header>
  <div class="start">
    <div class="heading">
      <h1>Website Studio</h1>
      {#if ready}<button onclick={() => (manual = true)}><Icon name="add" />Start manually</button>{/if}
    </div>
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
      {#if manual}<Dialog open title="Start manually" onclose={() => (manual = false)}>
          <div class="manual">
            <label>Site name<input id="manual-name" maxlength="64" bind:value={name} /></label>
            <label>
              Start with<select bind:value={sample}>
                <option value={true}>Kyoto travel guide · 5 pages</option><option value={false}>
                  One page
                </option>
              </select>
            </label>
            <button
              class="primary"
              disabled={!name.trim()}
              onclick={() => {
                manual = false;
                editing = true;
              }}
            >
              Open storyboard
            </button>
          </div>
        </Dialog>{/if}
      <div class="heading">
        <h2>Saved websites</h2>
        <input
          type="search"
          aria-label="Search websites"
          placeholder="Search this page"
          bind:value={filter}
        />
      </div>
      <div class="projects">
        {#each sites
          .slice(0, 20)
          .filter((s) => String(s.name)
              .toLowerCase()
              .includes(filter.trim().toLowerCase())) as site (site.id)}
          {@const snapshot = cover(site)}
          <article class="entry">
            <div inert class="tile">
              {#if snapshot}<div class="mini">
                  <Page page={snapshot.pages[0]} theme={snapshot.theme} index={0} />
                </div>{:else}<strong>{site.name}</strong>{/if}
            </div>
            <button onclick={() => open(site.id)}>
              <span>
                {site.name}{#if snapshot}<small>
                    {snapshot.pages.length}
                    {snapshot.pages.length === 1 ? 'page' : 'pages'}
                  </small>{/if}
              </span><em class:published={site.status === 'published'}>{site.status}</em>
            </button>
          </article>
        {:else}<p>{filter ? 'No matches on this page.' : 'No saved websites here yet.'}</p>{/each}
      </div>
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
  header,
  .heading {
    display: flex;
    gap: 14px;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
  }
  header {
    background: var(--surface);
    border-bottom: 1px solid var(--border-soft);
    padding: 12px 4%;
    font-size: var(--text-control);
    min-height: 68px;
  }
  header a {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: var(--hit-min);
    text-decoration: none;
    color: var(--text);
  }
  header strong {
    margin-right: auto;
  }
  .start {
    max-width: 1120px;
    margin: clamp(16px, 4vh, 44px) auto;
    padding: 0 24px 48px;
  }
  h1 {
    margin: 0;
  }
  .heading {
    margin-bottom: var(--space-5);
  }
  .heading input {
    width: min(220px, 100%);
  }
  .card {
    display: flex;
    gap: 16px;
    align-items: end;
    flex-wrap: wrap;
    margin-bottom: 28px;
  }
  .projects {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(290px, 100%), 1fr));
    gap: 20px;
    margin: 18px 0;
  }
  .entry {
    position: relative;
    min-width: 0;
    overflow: hidden;
    background: var(--surface);
    border-radius: var(--radius-card);
    box-shadow: var(--shadow);
  }
  .tile {
    container-type: inline-size;
    aspect-ratio: 1.85;
    overflow: hidden;
    background: white;
    color: #191919;
  }
  .mini {
    width: 1000px;
    transform-origin: top left;
    zoom: calc(100cqw / 1000px);
  }
  .entry button {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 8px;
    text-align: left;
    width: 100%;
    border: 0;
    border-radius: 0;
    padding: 16px;
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .entry button::after {
    content: '';
    position: absolute;
    inset: 0;
  }
  .entry:has(:focus-visible) {
    outline: 2px solid var(--focus);
    outline-offset: 2px;
  }
  .entry {
    transition: box-shadow var(--duration-normal);
  }
  .entry:hover {
    box-shadow: var(--shadow-raised);
  }
  .entry small {
    display: block;
    color: var(--text-muted);
    font-weight: 400;
    margin-top: 4px;
  }
  em {
    font: var(--weight-medium) var(--text-xs) var(--font-sans);
    background: var(--surface-2);
    border-radius: 24px;
    padding: 5px 10px;
    text-transform: capitalize;
  }
  .published {
    background: var(--ok-bg);
    color: var(--ok-fg);
  }
  .manual {
    display: grid;
    gap: 18px;
  }
  .manual label {
    display: grid;
    gap: 6px;
  }
  .manual input,
  .manual select {
    width: 100%;
  }
  .manual button {
    justify-self: start;
  }
</style>
