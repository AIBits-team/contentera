<script lang="ts">
  import { art } from './art';
  import Page from './Page.svelte';
  import {
    insertSection,
    pageTemplates,
    sections,
    templatePage,
    type PageTemplate,
    type Section
  } from './templates';
  import type { Site } from './site';
  let {
    site,
    index,
    brand,
    insert,
    create
  }: {
    site: Site;
    index: number;
    brand: string;
    insert: (item: Section) => void;
    create: (item: PageTemplate, name: string, path: string) => void;
  } = $props();
  let full = $state(false),
    choice = $state(0),
    title = $state(''),
    path = $state('');
  const items = $derived(full ? pageTemplates : sections);
  const sample = $derived.by(() => {
    const example = pageTemplates[choice] ?? pageTemplates[0];
    const page = templatePage(example, title || example.name, path, site.pages.length, brand);
    if (full) page.links = [{ label: site.pages[index].name, to: site.pages[index].id }];
    if (!full) {
      page.blocks = [];
      page.grids = [];
      insertSection(page, sections[choice], 0, 0);
    }
    return page;
  });
  function select(i: number) {
    choice = i;
    title = items[i].name;
    const slug = '/' + title.toLowerCase().replaceAll(' ', '-');
    path = slug;
    for (let n = 2; site.pages.some((p) => p.path === path); n++) path = slug + '-' + n;
  }
</script>

<div class="mb-4 flex gap-2">
  {#each ['Sections', 'Pages'] as type, i (type)}
    <button class="aria-pressed:border-accent aria-pressed:bg-page aria-pressed:text-link"
      aria-pressed={full === !!i}
      onclick={() => {
        full = !!i;
        select(0);
      }}
    >
      {type}
    </button>
  {/each}
</div>
<div class="grid grid-cols-[160px_minmax(0,1fr)] gap-5 max-[650px]:block">
  <div class="max-h-[58dvh] overflow-auto max-[650px]:flex max-[650px]:gap-1.5">
    {#each items as item, i (item.name)}
      <button class="mx-0 mt-0 mb-2 block w-full p-1.5 text-left text-sm aria-pressed:border-accent aria-pressed:bg-page aria-pressed:text-link max-[650px]:min-w-30" aria-pressed={choice === i} onclick={() => select(i)}>
        <img class="mb-1.5 block w-full rounded-xs" alt="" src={art[item.art]} />{item.name}
      </button>
    {/each}
  </div>
  <div class="max-h-[58dvh] overflow-auto">
    {#if full}
      <label class="mx-0 my-2 block">Page name<input class="w-full" maxlength="64" bind:value={title} /></label>
      <label class="mx-0 my-2 block">Page path<input class="w-full" maxlength="180" bind:value={path} /></label>
      <p class="mx-0 mt-0 mb-3 text-control">Adds a new page linked from {site.pages[index].name}. Existing content stays in place.</p>
      <button
        class="primary"
        disabled={!title.trim() || !path.trim()}
        onclick={() => create(pageTemplates[choice], title.trim(), path.trim())}
      >
        Create connected page
      </button>
    {:else}
      <p class="mx-0 mt-0 mb-3 text-control">Adds an editable section below the current top-level row.</p>
      <button class="primary" onclick={() => insert(sections[choice])}>Insert section</button>
    {/if}
    <div class="preview mt-3.5 [zoom:0.78]" inert>
      <Page fragment={!full} page={sample} index={full ? site.pages.length : index} theme={site.theme} />
    </div>
  </div>
</div>
