<script lang="ts">
  import { art } from './art';
  import Page from './Page.svelte';
  import { sections, pageTemplates, templatePage } from './templates';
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
    insert: (item: (typeof sections)[number]) => void;
    create: (item: (typeof pageTemplates)[number], name: string, path: string) => void;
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
      const item = sections[choice];
      page.blocks = item.blocks;
      page.grids = [{ spans: item.spans, counts: item.spans.map(() => 1), gap: 16 }];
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

<div class="switch">
  {#each ['Sections', 'Pages'] as type, i (type)}
    <button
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
<div class="library">
  <div class="list">
    {#each items as item, i (item.name)}
      <button aria-pressed={choice === i} onclick={() => select(i)}>
        <img alt="" src={art[item.art]} />{item.name}
      </button>
    {/each}
  </div>
  <div class="sample">
    {#if full}
      <label>Page name<input maxlength="64" bind:value={title} /></label>
      <label>Page path<input maxlength="180" bind:value={path} /></label>
      <p>Adds a new page linked from {site.pages[index].name}. Existing content stays in place.</p>
      <button
        class="primary"
        disabled={!title.trim() || !path.trim()}
        onclick={() => create(pageTemplates[choice], title.trim(), path.trim())}
      >
        Create connected page
      </button>
    {:else}
      <p>Adds an editable section below the current top-level row.</p>
      <button class="primary" onclick={() => insert(sections[choice])}>Insert section</button>
    {/if}
    <div class="preview" inert>
      <Page fragment={!full} page={sample} index={full ? site.pages.length : index} theme={site.theme} />
    </div>
  </div>
</div>

<style>
  .switch {
    display: flex;
    gap: 8px;
    margin-bottom: 16px;
  }
  .library {
    display: grid;
    grid-template-columns: 160px minmax(0, 1fr);
    gap: 20px;
  }
  .list,
  .sample {
    max-height: 58dvh;
    overflow: auto;
  }
  .list button {
    display: block;
    text-align: left;
    width: 100%;
    font-size: 13px;
    padding: 6px;
    margin: 0 0 8px;
  }
  button[aria-pressed='true'] {
    color: var(--accent);
    border-color: var(--accent);
    background: var(--surface-2);
  }
  img {
    display: block;
    width: 100%;
    border-radius: 5px;
    margin-bottom: 6px;
  }
  label {
    display: block;
    margin: 8px 0;
  }
  input {
    width: 100%;
  }
  p {
    margin: 0 0 12px;
    font-size: 14px;
  }
  .preview {
    margin-top: 14px;
    zoom: 0.78;
  }
  @media (max-width: 650px) {
    .library {
      display: block;
    }
    .list {
      display: flex;
      gap: 6px;
    }
    .list button {
      min-width: 120px;
    }
  }
</style>
