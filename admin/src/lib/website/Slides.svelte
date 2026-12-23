<script lang="ts">
  import type { Snippet } from 'svelte';
  import { carousel } from './behaviors';
  import type { Block } from './site';
  let {
    block,
    media,
    editing = false,
    quotes = false
  }: { block: Block; media: Snippet<[string, string, number]>; editing?: boolean; quotes?: boolean } = $props();
  const o = $derived(block.settings ?? {});
  const items = $derived(o.entries ?? []);
</script>

{#snippet arrow(path: string)}<svg aria-hidden="true" viewBox="0 0 24 24" width="22" height="22">
    <path d={path} fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" />
  </svg>{/snippet}

{#key JSON.stringify(o) + editing}
  <div
    class="carousel"
    role="group"
    aria-roledescription="carousel"
    aria-label={block.heading}
    style:--columns={o.columns ?? 1}
    data-carousel
    data-every={o.autoplay && !editing ? (o.every ?? 6) : undefined}
    use:carousel
  >
    <!-- svelte-ignore a11y_no_noninteractive_tabindex (keyboard users scroll the slides) -->
    <ul data-track tabindex="0" aria-label={block.heading + ' slides'}>
      {#each items as slide, i (i)}
        <li>
          {#if quotes}<blockquote>“{slide.detail}”</blockquote>{:else}{@render media(slide.image, slide.label, i)}{/if}
          {#if slide.label}<strong>{slide.label}</strong>{/if}
          {#if slide.detail && !quotes}<p>{slide.detail}</p>{/if}
          {#if slide.url}<a href={slide.url}>Explore {slide.label} →</a>{/if}
        </li>
      {/each}
    </ul>
    <div class="controls" data-controls hidden>
      <button data-step="-1" aria-label="Previous slide">{@render arrow('M15 5l-7 7 7 7')}</button>
      <div class="dots">
        {#each items as slide, i (i)}<button
            data-dot
            aria-label={'Slide ' + (i + 1) + (slide.label ? ': ' + slide.label : '')}
          ></button>{/each}
      </div>
      {#if o.autoplay && !editing}<button data-pause aria-label="Pause slides" hidden>
          <span class="on">{@render arrow('M9 6v12M15 6v12')}</span>
          <span class="off">{@render arrow('M8 5v14l11-7z')}</span>
        </button>{/if}
      <button data-step="1" aria-label="Next slide">{@render arrow('M9 5l7 7-7 7')}</button>
    </div>
  </div>
{/key}

<style>
  .carousel {
    margin-top: 32px;
    --gap: clamp(16px, 2cqw, 40px);
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    gap: var(--gap);
    overflow-x: auto;
    overscroll-behavior-x: contain;
    scroll-snap-type: x mandatory;
    scrollbar-width: none;
    border-radius: var(--round);
  }
  li {
    --shown: var(--columns);
    flex: 0 0 calc((100% - (var(--shown) - 1) * var(--gap)) / var(--shown));
    min-width: 0;
    scroll-snap-align: start;
  }
  .carousel li :global(:is(img, .picture)) {
    margin-bottom: 16px;
  }
  li strong {
    display: block;
    margin: 0 0 6px;
    font: var(--weight) 1.25em/1.25 var(--display);
  }
  blockquote {
    margin: 0 0 20px;
    font: 500 1.3em/1.45 var(--display);
  }
  li p {
    margin: 0;
    color: var(--muted);
    max-width: 65ch;
  }
  li a {
    display: inline-block;
    padding-block: 10px;
    color: inherit;
    font-weight: 600;
  }
  .controls {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    margin-top: 14px;
  }
  .controls[hidden] {
    display: none;
  }
  .carousel button {
    display: grid;
    place-items: center;
    width: 44px;
    height: 44px;
    min-height: 44px;
    padding: 0;
    border: 1px solid var(--line);
    border-radius: 50%;
    background: none;
    color: var(--fg);
    cursor: pointer;
  }
  .carousel button[hidden] {
    display: none;
  }
  .carousel button:hover {
    background: var(--card);
  }
  .dots {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
  }
  .carousel .dots button {
    width: 26px;
    border: 0;
  }
  .dots button::before {
    content: '';
    width: 10px;
    height: 10px;
    border-radius: 50%;
    border: 2px solid var(--fg);
  }
  .dots button:global([aria-current])::before {
    background: var(--fg);
  }
  .on,
  .off {
    display: grid;
  }
  .off,
  button:global([data-stopped]) .on {
    display: none;
  }
  button:global([data-stopped]) .off {
    display: grid;
  }
  /* On a phone the next slide peeks in, so people see that they can swipe. */
  @container (max-width: 700px) {
    li {
      --shown: min(var(--columns), 2);
    }
  }
  @container (max-width: 520px) {
    li {
      flex-basis: calc(100% - 28px);
    }
  }
</style>
