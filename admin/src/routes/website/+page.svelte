<script lang="ts">
  import Icon from '#lib/components/Icon.svelte';
  import { onMount } from 'svelte';
  import { page } from '$app/state';
  import { answerForms } from '#lib/website/answers.ts';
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
  import WithTheme from '#lib/website/WithTheme.svelte';
  import EngineOptions, { type EngineId } from '#lib/website/EngineOptions.svelte';
  let manual = $state(false),
    engine = $state<EngineId>('svelte');
  import Dialog from '#lib/components/kit/Dialog.svelte';
  let filter = $state('');
  function cover(item: Item) {
    try {
      return parseSite(item.document);
    } catch {
      return null;
    }
  }
  import DeleteWebsite from '#lib/website/DeleteWebsite.svelte';
  import { toasts } from '#lib/stores/toasts.svelte.ts';
  let deleting = $state.raw<Item | null>(null);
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
    void run(async () => {
      const source = page.url.searchParams.get('answers');
      if (source) await openAnswers(source).catch(async (e) => {
        await list();
        throw e;
      });
      if (!editing) await list();
    });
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
  let answers = $state('');
  /** The bell opens the answers of one form: /website?answers=contact_answers */
  async function openAnswers(source: string) {
    for (let from = 0; ; from += 50) {
      const { data } = await api.listItems(collection, { fields: ['id', 'document'], limit: 50, offset: from, sort: ['-updated_at'] });
      const item = data.find((site) => JSON.stringify(site.document).includes('"source":"' + source + '"'));
      if (item) {
        loaded = await loadSite(item.id);
        if (!answerForms(loaded.site).some((f) => f.source === source)) break;
        answers = source;
        editing = true;
        return;
      }
      if (data.length < 50) break;
    }
    loaded = null;
    throw Error('No website uses these answers any more. You find them under Content.');
  }
  function started(): Site {
    const site = upgrade(sample ? starter() : { version: 2, pages: [makePage('Home', '/', 0)] }, name);
    return engine === 'astro' ? parseSite({ ...site, engine }) : site;
  }
  function open(id: string) {
    void run(async () => {
      loaded = await loadSite(id);
      editing = true;
    });
  }

  const headingClass = 'mb-6 flex flex-wrap items-center justify-between gap-3.5';
</script>

<svelte:head><title>Website Studio · Contentera</title></svelte:head>
{#if editing}
  <Studio
    initial={loaded}
    initialSite={loaded?.site ??
      generated ??
      started()}
    name={loaded?.name ?? name.trim()}
    {answers}
    close={() => {
      editing = false;
      answers = '';
      loaded = null;
      generated = null;
      offset = 0;
      void run(list);
    }}
  />
{:else}
  <header class="flex min-h-17 flex-wrap items-center justify-between gap-3.5 border-b border-line-soft bg-panel px-[4%] py-3 text-control"><a class="inline-flex min-h-11 items-center gap-1.5 text-fg no-underline" href="/home"><Icon name="chevron-left" size={18} />Contentera</a><strong class="mr-auto">Website Studio</strong><ThemeToggle /></header>
  <div class="start mx-auto my-[clamp(16px,4vh,44px)] max-w-setup px-6 pt-0 pb-12 has-[.wizard.planning]:[&>.wizard~*]:hidden">
    <div class={['heading', headingClass]}>
      <h1 class="m-0">Website Studio</h1>
      {#if ready}<button onclick={() => {
            engine = 'svelte';
            manual = true;
          }}><Icon name="add" />Start manually</button>{/if}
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
          <div class="grid gap-4.5">
            <label class="grid gap-1.5">Site name<input class="w-full" id="manual-name" maxlength="64" bind:value={name} /></label>
            <label class="grid gap-1.5">
              Start with<select class="w-full" bind:value={sample}>
                <option value={true}>Kyoto travel guide · 5 pages</option><option value={false}>
                  One page
                </option>
              </select>
            </label>
            <div class="grid gap-1.5">
              <span>Website engine</span>
              <EngineOptions bind:picked={engine} notes={false} />
              <span class="text-sm text-muted">Pages look the same with both. You can change it later in the Storyboard.</span>
            </div>
            <button
              class="primary justify-self-start"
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
      <div class={['heading', headingClass]}>
        <h2 class="m-0">Saved websites</h2>
        <input class="w-[min(220px,100%)]"
          type="search"
          aria-label="Search websites"
          placeholder={offset || sites.length > 20 ? 'Search this page' : 'Search websites'}
          bind:value={filter}
        />
      </div>
      <div class="my-4.5 grid grid-cols-[repeat(auto-fill,minmax(min(290px,100%),1fr))] gap-5">
        {#each sites
          .slice(0, 20)
          .filter((s) => String(s.name)
              .toLowerCase()
              .includes(filter.trim().toLowerCase())) as site (site.id)}
          {@const snapshot = cover(site)}
          <article class="entry relative min-w-0 overflow-hidden rounded-lg bg-panel shadow-card transition-shadow duration-220 ease-[ease] hover:shadow-raised has-[:focus-visible]:outline-2 has-[:focus-visible]:outline-offset-2 has-[:focus-visible]:outline-link">
            <div inert class="@container aspect-[1.85] overflow-hidden bg-white text-[#191919]">
              {#if snapshot}<div class="w-250 [transform-origin:top_left] [zoom:calc(100cqw_/_1000px)]">
                  <WithTheme site={snapshot}><Page page={snapshot.pages[0]} theme={snapshot.theme} index={0} /></WithTheme>
                </div>{:else}<strong>{site.name}</strong>{/if}
            </div>
            <div class="flex items-center pr-2">
            <button class="flex min-w-0 flex-1 items-center justify-between gap-2 rounded-none border-0 p-4 text-left font-semibold wrap-anywhere after:absolute after:inset-0" onclick={() => open(site.id)}>
              <span>
                {site.name}{#if snapshot}<small class="mt-1 block font-normal text-muted">
                    {snapshot.pages.length}
                    {snapshot.pages.length === 1 ? 'page' : 'pages'}
                  </small>{/if}
              </span><em class="rounded-[24px] bg-page px-2.5 py-1.25 font-sans text-xs leading-[normal] font-label capitalize not-italic [&.published]:bg-ok-bg [&.published]:text-ok-fg" class:published={site.status === 'published'}>{site.status}</em>
            </button>
            <button class="relative grid size-11 flex-none place-items-center rounded-full border-0 bg-transparent p-0 text-muted hover:not-disabled:bg-danger-bg hover:not-disabled:text-danger-fg" aria-label={'Delete ' + site.name} title="Delete website" onclick={() => (deleting = site)}><Icon name="delete" size={20} /></button>
            </div>
          </article>
        {:else}<p>{filter ? 'No matches on this page.' : 'No saved websites here yet.'}</p>{/each}
      </div>
      {#if deleting}
        <DeleteWebsite
          id={deleting.id}
          name={String(deleting.name)}
          close={() => (deleting = null)}
          deleted={() => {
            toasts.ok(deleting?.name + ' was deleted.');
            deleting = null;
            // The last website of a page leaves that page empty.
            if (sites.length === 1) offset = Math.max(0, offset - 20);
            void run(list);
          }}
        />
      {/if}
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
        <div class="card mb-7 flex flex-wrap items-end gap-4">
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
