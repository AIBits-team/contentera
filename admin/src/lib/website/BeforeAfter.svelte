<script lang="ts">
  import type { Snippet } from 'svelte';
  import { compare } from './behaviors';
  import type { Block } from './site';
  let { block, media }: { block: Block; media: Snippet<[string, string, number]> } = $props();
  const [before, after] = $derived(block.settings?.entries ?? []);
</script>

{#if before && after}{#key JSON.stringify(block.settings)}
    <div class="compare site:[--at:50%] site:relative site:grid site:mt-7 site:rounded-theme site:overflow-hidden site:has-[input:focus-visible]:outline-3 site:has-[input:focus-visible]:outline-brand site:has-[input:focus-visible]:outline-offset-3 site:noscript:grid-cols-2 site:noscript:gap-3" data-compare use:compare>
      <figure class="site:col-1 site:row-1 site:m-0 site:relative">
        {@render media(before.image, before.detail || before.label, 0)}
        <figcaption class="site:absolute site:bottom-3 site:left-3 site:px-3 site:py-1 site:rounded-[99px] site:bg-[#000000b8] site:text-[#fff] site:font-fine site:text-note">{before.label}</figcaption>
      </figure>
      <figure class="site:col-1 site:row-1 site:m-0 site:relative site:[clip-path:inset(0_0_0_var(--at))] site:noscript:col-2 site:noscript:[clip-path:none]">
        {@render media(after.image, after.detail || after.label, 2)}
        <figcaption class="site:absolute site:bottom-3 site:right-3 site:px-3 site:py-1 site:rounded-[99px] site:bg-[#000000b8] site:text-[#fff] site:font-fine site:text-note">{after.label}</figcaption>
      </figure>
      <span
        class="site:absolute site:inset-y-0 site:left-(--at) site:w-1 site:-translate-x-1/2 site:bg-[#fff] site:shadow-[0_0_6px_#0006] site:pointer-events-none site:noscript:hidden"
      >
        <svg
          aria-hidden="true"
          viewBox="0 0 24 24"
          class="site:absolute site:top-1/2 site:left-1/2 site:size-11 site:p-2.5 site:-translate-1/2 site:rounded-full site:bg-[#fff] site:shadow-[0_1px_6px_#0007]"
        >
          <path d="M9 7l-5 5 5 5M15 7l5 5-5 5" fill="none" stroke="#111" stroke-width="2" />
        </svg>
      </span>
      <input type="range" class="site:absolute site:inset-0 site:w-full site:h-full site:m-0 site:opacity-0 site:cursor-ew-resize site:[touch-action:pan-y] site:noscript:hidden" min="0" max="100" value="50" aria-label={'Compare ' + before.label + ' and ' + after.label} />
    </div>
  {/key}{/if}
