<script lang="ts">
  import type { Snippet } from 'svelte';
  import { carousel } from './behaviors';
  import { own } from './own';
  import type { Block } from './site';
  let {
    block,
    media,
    editing = false,
    quotes = false
  }: { block: Block; media: Snippet<[string, string, number]>; editing?: boolean; quotes?: boolean } = $props();
  const o = $derived(block.settings ?? {});
  const round =
    'site:grid site:place-items-center site:size-11 site:min-h-11 site:p-0 site:[border:1px_solid_var(--line)] site:rounded-full site:bg-transparent site:text-fg site:cursor-pointer site:hover:bg-card site:[&[hidden]]:hidden';
  const items = $derived(o.entries ?? []);
</script>

{#snippet arrow(path: string)}<svg aria-hidden="true" viewBox="0 0 24 24" width="22" height="22">
    <path d={path} fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" />
  </svg>{/snippet}

{#key JSON.stringify(o) + editing}
  <div
    class={['carousel site:mt-8 site:[--gap:clamp(16px,2cqw,40px)]', own({ '--columns': o.columns ?? 1 })]}
    role="group"
    aria-roledescription="carousel"
    aria-label={block.heading}
    data-carousel
    data-every={o.autoplay && !editing ? (o.every ?? 6) : undefined}
    use:carousel
  >
    <!-- svelte-ignore a11y_no_noninteractive_tabindex (keyboard users scroll the slides) -->
    <ul
      class="site:flex site:gap-(--gap) site:m-0 site:p-0 site:list-none site:rounded-theme site:overflow-x-auto site:overscroll-x-contain site:snap-x site:snap-mandatory site:[scrollbar-width:none]"
      data-track
      tabindex="0"
      aria-label={block.heading + ' slides'}
    >
      {#each items as slide, i (i)}
        <li
          class="site:[--shown:var(--columns)] site:half:[--shown:min(var(--columns),2)] site:flex-[0_0_calc((100%-(var(--shown)-1)*var(--gap))/var(--shown))] site:slim:basis-[calc(100%-28px)] site:min-w-0 site:snap-start"
        >
          {#if quotes}<blockquote class="site:mx-0 site:mt-0 site:mb-5 site:font-display site:font-[500] site:text-[1.3em]/[1.45]">“{slide.detail}”</blockquote>{:else}{@render media(slide.image, slide.label, i)}{/if}
          {#if slide.label}<strong class="site:block site:mx-0 site:mt-0 site:mb-1.5 site:font-sub site:font-subtitle site:text-[length:var(--subheading-size,1.25em)]/[var(--subheading-line,1.25)] site:tracking-subtitle">{slide.label}</strong>{/if}
          {#if slide.detail && !quotes}<p class="site:m-0 site:max-w-prose site:text-muted">{slide.detail}</p>{/if}
          {#if slide.url}<a class="site:inline-block site:py-2.5 site:text-inherit site:font-[600]" href={slide.url}>Explore {slide.label} →</a>{/if}
        </li>
      {/each}
    </ul>
    <div class="site:flex site:items-center site:justify-center site:gap-2 site:mt-3.5 site:[&[hidden]]:hidden" data-controls hidden>
      <button class={round} data-step="-1" aria-label="Previous slide">{@render arrow('M15 5l-7 7 7 7')}</button>
      <div class="site:flex site:flex-wrap site:justify-center">
        {#each items as slide, i (i)}<button
            class="site:group site:grid site:place-items-center site:w-6.5 site:h-11 site:min-h-11 site:p-0 site:border-0 site:rounded-full site:bg-transparent site:text-fg site:cursor-pointer site:hover:bg-card site:before:content-[''] site:before:size-2.5 site:before:rounded-full site:before:[border:2px_solid_var(--fg)] site:aria-[current]:before:bg-fg"
            data-dot
            aria-label={'Slide ' + (i + 1) + (slide.label ? ': ' + slide.label : '')}
          ></button>{/each}
      </div>
      {#if o.autoplay && !editing}<button class={'site:group ' + round} data-pause aria-label="Pause slides" hidden>
          <span class="site:grid site:group-data-stopped:hidden">{@render arrow('M9 6v12M15 6v12')}</span>
          <span class="site:hidden site:group-data-stopped:grid">{@render arrow('M8 5v14l11-7z')}</span>
        </button>{/if}
      <button class={round} data-step="1" aria-label="Next slide">{@render arrow('M9 5l7 7-7 7')}</button>
    </div>
  </div>
{/key}
