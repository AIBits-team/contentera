<script lang="ts">
  import type { Block } from './site';
  import { records } from './delivery';
  let { block, publicView }: { block: Block; publicView: boolean } = $props();
  const o = $derived(block.settings ?? {}),
    kind = $derived(block.kind),
    limit = $derived(o.limit ?? 6);
  const field = 'site:w-full site:min-w-0 site:p-2.5 site:border site:border-current site:rounded-theme site:bg-transparent site:text-inherit';
  const press = 'site:px-4 site:py-2.5 site:border-0 site:rounded-press site:bg-brand site:text-on-brand site:outlines:bg-transparent site:outlines:text-inherit site:outlines:shadow-[inset_0_0_0_1.5px_currentColor] site:justify-self-start';
  const words = 'site:whitespace-pre-wrap';
  let offset = $state(0),
    search = $state(''),
    query = $state(''),
    filter = $state(''),
    category = $state('');
</script>

<h2>{block.heading}</h2>
{#if block.text}<p class={words}>{block.text}</p>{/if}
{#if !['Article detail', 'Related posts'].includes(kind)}
  <form
    class="site:flex site:flex-wrap site:gap-3.5"
    onsubmit={(e) => {
      e.preventDefault();
      query = search.trim();
      category = filter.trim();
      offset = 0;
    }}
  >
    <input class={field + ' site:flex-[1_1_120px]'} aria-label="Search content" type="search" placeholder="Search…" bind:value={search} />
    {#if o.filterField}<input
        class={field + ' site:flex-[1_1_120px]'}
        aria-label="Filter value"
        placeholder={o.filterField}
        bind:value={filter}
      />{/if}
    <button class={press}>Search</button>
  </form>
{/if}
{#await records(o, offset, query, category || o.match || '')}
  <p class={words}>Loading…</p>
{:then result}
  {#each result.items as item, i (i)}
    {#if kind === 'Article detail'}<article>
        <h3>{item.title}</h3>
        <p class={words}>{item.body}</p>
      </article>
    {:else}<details class="site:py-[15px] site:border-b site:border-[#80808055]">
        <summary class="site:cursor-pointer site:font-[700]">{item.title} {item.category}</summary>
        <p class={words}>{item.body}</p>
      </details>{/if}
  {:else}<p class={words}>No matching content.</p>{/each}
  {#if offset || result.more}
    <button class={press} disabled={!offset} onclick={() => (offset = Math.max(0, offset - limit))}>Previous</button>
    <span class="site:mx-2.5">Page {Math.floor(offset / limit) + 1}</span>
    <button class={press} disabled={!result.more} onclick={() => (offset += limit)}>Next</button>
  {/if}
{:catch}<p class={words}>
    {publicView ? 'Content unavailable.' : 'Check the field names and public read permissions.'}
  </p>{/await}
