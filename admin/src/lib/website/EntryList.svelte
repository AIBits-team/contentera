<!-- The entries of a content page: cards, a link for each category, and numbered pages. Plain links, no script. -->
<script lang="ts">
  import Art from './Art.svelte';
  import { picture } from './delivery';
  import type { Listing } from './entries';
  import type { Block } from './site';
  let { block, href, follow, fresh, top, title, words }: {
    block: Block;
    href?: (id: string) => string;
    /** Studio opens the entry with this address itself. */
    follow?: (id: string, path: string) => void;
    fresh: boolean;
    top: boolean;
    title: string;
    words: string;
  } = $props();
  const sample: Listing = {
    name: '',
    items: [1, 2, 3].map((n) => ({ title: 'Entry ' + n, text: '', href: '', image: '' })),
    topics: [],
    pages: [],
    at: 0
  };
  const list = $derived(block.listing ?? (href ? { ...sample, items: [] } : sample));
  const pictures = $derived(!block.listing || list.items.some((i) => i.image));
  /** The first and last page, and the ones around this one. A number of 0 stands for the pages between. */
  const steps = $derived(
    list.pages
      .map((_, i) => (i === 0 || i === list.pages.length - 1 || Math.abs(i - list.at) <= 1 ? i + 1 : 0))
      .filter((n, i, all) => n || all[i - 1])
  );
  const chip =
    'site:inline-flex site:items-center site:justify-center site:min-w-11 site:min-h-11 site:px-4 site:box-border site:rounded-theme site:border site:border-solid site:border-[#80808055] site:text-inherit site:no-underline site:hover:underline site:aria-[current]:bg-brand site:aria-[current]:text-on-brand site:aria-[current]:border-transparent';
  const shot = 'site:block site:w-full site:aspect-[3/2] site:object-cover site:rounded-theme site:overflow-hidden';
</script>

<svelte:element this={top ? 'h1' : 'h2'} class={title}>{block.heading}</svelte:element>
{#if block.text}<p class={words}>{block.text}</p>{/if}
{#if list.topics.length}
  <nav class="site:flex site:flex-wrap site:gap-2 site:mt-6" aria-label={block.heading}>
    {#each list.topics as t (t.href)}<a class={chip} href={href ? t.href : undefined} aria-current={t.current ? 'page' : undefined}>{t.label}</a>{/each}
  </nav>
{/if}
<div
  class={[
    'entries site:grid site:mt-7',
    fresh
      ? 'site:grid-cols-[repeat(auto-fill,minmax(min(100%,var(--card-min)),1fr))] site:gap-(--card-gap)'
      : 'site:grid-cols-3 site:gap-5 site:narrow:grid-cols-1'
  ]}
>
  {#each list.items as item, i (i)}
    <article class="site:relative site:min-w-0">
      {#if item.image}
        {#await picture(item.image)}<div class={shot}></div>{:then img}<img
            class={shot}
            src={img.src}
            srcset={img.srcset}
            sizes={img.srcset && '(max-width:700px) 100vw, 400px'}
            loading="lazy"
            decoding="async"
            alt=""
          />{:catch}<div class={shot}></div>{/await}
      {:else if pictures}<div class={shot}><Art n={i + 1} /></div>{/if}
      <h3 class={['site:mb-0 site:font-display site:text-[1.3em]/[1.25]', pictures ? 'site:mt-4' : 'site:mt-0', fresh ? 'site:font-title' : 'site:font-[400]']}>
        <a class="site:text-inherit site:no-underline site:hover:underline site:after:absolute site:after:inset-0" href={href ? item.href : follow && item.href ? '#entry' : undefined}
          onclick={follow &&
            ((e) => {
              e.preventDefault();
              if (item.href) follow(block.settings!.of!, item.href);
            })}>{item.title}</a>
      </h3>
      {#if item.text}<p class={['site:mx-0 site:mt-1.5 site:mb-0', fresh && 'site:text-muted']}>{item.text}</p>{/if}
    </article>
  {/each}
</div>
{#if list.pages.length > 1}
  <nav class="site:flex site:flex-wrap site:items-center site:justify-center site:gap-2 site:mt-10" aria-label={list.name}>
    {#each steps as n, i (i)}{#if n}<a
          class={chip}
          href={href ? list.pages[n - 1] : undefined}
          rel={n === list.at ? 'prev' : n === list.at + 2 ? 'next' : undefined}
          aria-current={n === list.at + 1 ? 'page' : undefined}>{n}</a>{:else}<span aria-hidden="true">…</span>{/if}{/each}
  </nav>
{/if}
{#if list.all}<p class="site:mx-0 site:mt-8 site:mb-0"><a class={chip} href={href ? list.all.href : undefined}>{list.all.label} →</a></p>{/if}
