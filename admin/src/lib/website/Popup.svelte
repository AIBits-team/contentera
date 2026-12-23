<script lang="ts">
  import Buttons from './Buttons.svelte';
  import { picture } from './delivery';
  import { popup } from './behaviors';
  import { messageKey } from './message';
  import type { Block, WebPage } from './site';
  let {
    block,
    page,
    href,
    follow,
    editLink
  }: {
    block: Block;
    page: WebPage;
    href?: (id: string) => string;
    follow?: (id: string) => void;
    editLink?: (i: number) => void;
  } = $props();
  const o = $derived(block.settings ?? {});
  const box =
    'site:p-0 site:border-0 site:rounded-[max(var(--round),12px)] site:max-h-[calc(100dvh-32px)] site:overflow-auto site:bg-paper site:text-ink site:text-[17px]/[1.5] site:text-left site:shadow-[0_24px_70px_#00000059] site:backdrop:bg-[#000000a6] ';
  const key = $derived(messageKey(block, page));
</script>

{#snippet message()}
  {#if block.image}{#await picture(block.image) then img}<img
        class="site:block site:w-full site:h-auto site:aspect-[16/9] site:object-cover site:m-0"
        src={img.src}
        srcset={img.srcset}
        sizes={img.srcset && '480px'}
        loading={img.srcset ? 'lazy' : undefined}
        alt={o.alt || img.alt}
      />{:catch}<span></span>{/await}{/if}
  <div class="site:p-7">
    <h2 class="site:mt-0 site:mr-10 site:mb-2.5 site:ml-0 site:font-display site:font-title site:text-[1.6em]/[1.15]">{block.heading}</h2>
    {#if block.text}<p class="site:m-0 site:whitespace-pre-wrap">{block.text}</p>{/if}
    <Buttons {block} {page} {href} {follow} {editLink} />
  </div>
  <button class="site:absolute site:top-2.5 site:right-2.5 site:grid site:place-items-center site:size-11 site:min-h-11 site:p-0 site:border-0 site:rounded-full site:bg-paper site:text-ink site:cursor-pointer" data-close aria-label="Close message">
    <svg aria-hidden="true" viewBox="0 0 24 24" width="20" height="20">
      <path d="M6 6l12 12M18 6L6 18" stroke="currentColor" stroke-width="2" stroke-linecap="round" />
    </svg>
  </button>
{/snippet}

{#if editLink}
  <p class="site:m-0 site:px-3 site:py-1.5 site:font-[system-ui] site:text-[13px]/[1.4] site:text-center site:bg-(--color-selected) site:text-(--color-link)">Visitors see this popup after {o.wait ?? 8} seconds. It takes no space on the page.</p>
  <div class={box + 'site:relative site:max-w-[480px] site:mx-auto site:my-4'}>{@render message()}</div>
{:else}{#key key + JSON.stringify(o)}
    <dialog
      class={box + 'site:m-auto site:w-[min(calc(100vw-32px),480px)]'}
      aria-label={block.heading}
      data-popup
      data-key={key}
      data-from={o.from || undefined}
      data-until={o.until || undefined}
      data-wait={o.wait ?? 8}
      data-again={o.again ?? 7}
      use:popup
    >
      {@render message()}
    </dialog>
  {/key}{/if}
