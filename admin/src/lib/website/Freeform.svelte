<script lang="ts">
  import type { Snippet } from 'svelte';
  import { leftward, shape, styles, type Free } from './free';
  import type { Block } from './site';
  let {
    free,
    gap,
    blocks,
    part,
    tools
  }: {
    free: Free;
    gap: number;
    blocks: Block[];
    part: Snippet<[number]>;
    /** Handles and guides of the editor. */
    tools?: Snippet;
  } = $props();
  const shapes = $derived(blocks.map((b) => shape(b.kind)));
  const look = $derived(styles(free, shapes));
</script>

{#snippet element(i: number)}
  <div
    class={'el ' + shapes[i]}
    class:guest={look.on[i] !== undefined}
    class:over={free.Desktop[i].over}
    class:end={leftward(free.Desktop[i])}
    class:press={blocks[i].kind === 'Button'}
    data-el={i}
    style={look.parts[i]}
  >
    {@render part(i)}
    {#each look.on as host, k (k)}{#if host === i}{@render element(k)}{/if}{/each}
  </div>
{/snippet}
<div class="free" class:arranged={!!free.Phone} style={look.row} style:--between={gap + 4 + 'px'}>
  {#each look.on as host, i (i)}{#if host === undefined}{@render element(i)}{/if}{/each}
  {@render tools?.()}
</div>

<style>
  /*
   * The grid lines come from free.ts, as variables for each screen: d for desktop, t for tablet and p
   * for phone. Sizes in cqw measure the row, so the arrangement keeps its proportions.
   */
  .free {
    position: relative;
    display: grid;
    align-content: start;
    width: 100%;
    min-height: var(--dmin, 0);
    grid-template-columns: var(--dc);
    grid-template-rows: var(--dr);
  }
  .el {
    position: relative;
    grid-area: var(--da);
    align-self: start;
    min-width: 0;
    container-type: inline-size;
    /* A selected element does not rise above the ones that overlap it. */
    isolation: isolate;
  }
  .hug {
    container-type: normal;
    width: max-content;
    max-width: 100cqw;
  }
  /* On a narrow screen a button gets wider for its label up to its neighbour, then the label takes two lines. */
  .press {
    min-width: 100%;
    max-width: var(--dm);
  }
  .press > :global(section) {
    min-width: min-content;
  }
  .guest.press {
    min-width: min-content;
    max-width: none;
  }
  .hug.end {
    justify-self: end;
  }
  .over {
    z-index: 1;
  }
  .guest {
    position: absolute;
    z-index: 2;
    left: var(--dx);
    top: var(--dy);
  }
  .guest:not(.hug),
  .guest.press {
    width: var(--dw);
  }
  .fill > :global(section) {
    aspect-ratio: var(--dh);
  }
  .el.fill > :global(section > .cover.cover.cover) {
    position: absolute;
    inset: 0;
    height: 100%;
    min-height: 0;
    aspect-ratio: auto;
  }
  .el:has(> :global(section[data-away])) {
    display: none;
  }
  /* The space around an element is what people drag, so the element brings none of its own. */
  .el.el > :global(section) {
    /* A selected picture does not cover the badge on it. */
    z-index: auto;
    padding-top: 0;
  }
  .el.el :global(.inside.inside > :last-child),
  .el.hug :global(.actions.actions) {
    margin-block: 0;
  }
  .el.hug > :global(section:not(.tinted)) {
    background: none !important;
    box-shadow: none;
  }
  .el.hug :global(.inside.inside) {
    padding: var(--inner, 0);
  }
  .press :global(:is(.actions > *, .cta)) {
    flex: 1;
    box-sizing: border-box;
    width: 100%;
    text-align: center;
  }

  /* Tablet: the same arrangement, unless someone made another one. */
  :global(.tablet) .free {
    min-height: var(--tmin, var(--dmin, 0));
    grid-template-columns: var(--tc, var(--dc));
    grid-template-rows: var(--tr, var(--dr));
  }
  :global(.tablet) .el {
    grid-area: var(--ta, var(--da));
  }
  :global(.tablet) .press:not(.guest) {
    max-width: var(--tm, var(--dm));
  }
  :global(.tablet) .guest {
    left: var(--tx, var(--dx));
    top: var(--ty, var(--dy));
  }
  :global(.tablet) :is(.guest:not(.hug), .guest.press) {
    width: var(--tw, var(--dw));
  }
  :global(.tablet) .fill > :global(section) {
    aspect-ratio: var(--th, var(--dh));
  }
  @container website (max-width: 900px) {
    :global(.site:not(.simulated)) .free {
      min-height: var(--tmin, var(--dmin, 0));
      grid-template-columns: var(--tc, var(--dc));
      grid-template-rows: var(--tr, var(--dr));
    }
    :global(.site:not(.simulated)) .el {
      grid-area: var(--ta, var(--da));
    }
    :global(.site:not(.simulated)) .press:not(.guest) {
      max-width: var(--tm, var(--dm));
    }
    :global(.site:not(.simulated)) .guest {
      left: var(--tx, var(--dx));
      top: var(--ty, var(--dy));
    }
    :global(.site:not(.simulated)) :is(.guest:not(.hug), .guest.press) {
      width: var(--tw, var(--dw));
    }
    :global(.site:not(.simulated)) .fill > :global(section) {
      aspect-ratio: var(--th, var(--dh));
    }
  }

  /* Phone: one below the other, unless someone arranged it. */
  :global(.phone) .arranged {
    min-height: var(--pmin, 0);
    grid-template-columns: var(--pc);
    grid-template-rows: var(--pr);
  }
  :global(.phone) .arranged .el {
    grid-area: var(--pa);
  }
  :global(.phone) .arranged .press:not(.guest) {
    max-width: var(--pm);
  }
  :global(.phone) .arranged .guest {
    left: var(--px);
    top: var(--py);
  }
  :global(.phone) .arranged :is(.guest:not(.hug), .guest.press) {
    width: var(--pw);
  }
  :global(.phone) .arranged .fill > :global(section) {
    aspect-ratio: var(--ph);
  }
  :global(.phone) .free:not(.arranged) {
    display: flex;
    flex-direction: column;
    gap: var(--between);
    min-height: var(--pmin, 0);
  }
  :global(.phone) .free:not(.arranged) .el:not(.guest) {
    width: 100%;
  }
  :global(.phone) .free:not(.arranged) .hug:not(.guest) {
    width: auto;
    min-width: 0;
    max-width: 100%;
  }
  :global(.phone) .free:not(.arranged) .fill > :global(section) {
    aspect-ratio: var(--sh);
  }
  :global(.phone) .free:not(.arranged) .guest {
    left: var(--sx);
    top: var(--sy);
    translate: calc(-1 * var(--sx)) calc(-1 * var(--sy));
    width: max(var(--dw), min(100%, 220px));
  }
  :global(.phone) .free:not(.arranged) .guest.hug {
    width: auto;
  }
  @container website (max-width: 560px) {
    :global(.site:not(.simulated)) .arranged {
      min-height: var(--pmin, 0);
      grid-template-columns: var(--pc);
      grid-template-rows: var(--pr);
    }
    :global(.site:not(.simulated)) .arranged .el {
      grid-area: var(--pa);
    }
    :global(.site:not(.simulated)) .arranged .press:not(.guest) {
      max-width: var(--pm);
    }
    :global(.site:not(.simulated)) .arranged .guest {
      left: var(--px);
      top: var(--py);
    }
    :global(.site:not(.simulated)) .arranged :is(.guest:not(.hug), .guest.press) {
      width: var(--pw);
    }
    :global(.site:not(.simulated)) .arranged .fill > :global(section) {
      aspect-ratio: var(--ph);
    }
    :global(.site:not(.simulated)) .free:not(.arranged) {
      display: flex;
      flex-direction: column;
      gap: var(--between);
      min-height: var(--pmin, 0);
    }
    :global(.site:not(.simulated)) .free:not(.arranged) .el:not(.guest) {
      width: 100%;
    }
    :global(.site:not(.simulated)) .free:not(.arranged) .hug:not(.guest) {
      width: auto;
      min-width: 0;
      max-width: 100%;
    }
    :global(.site:not(.simulated)) .free:not(.arranged) .fill > :global(section) {
      aspect-ratio: var(--sh);
    }
    :global(.site:not(.simulated)) .free:not(.arranged) .guest {
      left: var(--sx);
      top: var(--sy);
      translate: calc(-1 * var(--sx)) calc(-1 * var(--sy));
      width: max(var(--dw), min(100%, 220px));
    }
    :global(.site:not(.simulated)) .free:not(.arranged) .guest.hug {
      width: auto;
    }
  }

  /* In the editor, the name of an element stands above it, because many are too small to cover. */
  .free.free :global(.selector) {
    top: auto;
    bottom: 100%;
    border-radius: 7px 7px 0 0;
    touch-action: none;
  }
  /* While someone drags, arrange.ts places every element. */
  .free:global([data-live]) {
    user-select: none;
    cursor: grabbing;
  }
  .free:global([data-live]) .el {
    position: absolute;
    /* Else the place counts from its grid lines. */
    grid-area: auto !important;
    translate: none;
    min-width: 0 !important;
    max-width: none !important;
    margin: 0;
  }
  @media (prefers-reduced-motion: no-preference) {
    .free:global([data-live]) .el {
      transition:
        left 150ms,
        top 150ms;
    }
  }
  .free:global([data-live]) .fill > :global(section) {
    height: 100%;
    aspect-ratio: auto;
  }
</style>
