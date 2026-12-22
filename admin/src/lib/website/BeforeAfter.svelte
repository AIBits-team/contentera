<script lang="ts">
  import type { Snippet } from 'svelte';
  import { compare } from './behaviors';
  import type { Block } from './site';
  let { block, media }: { block: Block; media: Snippet<[string, string, number]> } = $props();
  const [before, after] = $derived(block.settings?.entries ?? []);
</script>

{#if before && after}{#key JSON.stringify(block.settings)}
    <div class="compare" data-compare use:compare>
      <figure>
        {@render media(before.image, before.detail || before.label, 0)}
        <figcaption>{before.label}</figcaption>
      </figure>
      <figure class="top">
        {@render media(after.image, after.detail || after.label, 2)}
        <figcaption>{after.label}</figcaption>
      </figure>
      <span class="bar"></span>
      <input type="range" min="0" max="100" value="50" aria-label={'Compare ' + before.label + ' and ' + after.label} />
    </div>
  {/key}{/if}

<style>
  .compare {
    --at: 50%;
    position: relative;
    display: grid;
    margin-top: 28px;
    border-radius: var(--round);
    overflow: hidden;
  }
  figure {
    grid-area: 1/1;
    margin: 0;
    position: relative;
  }
  .compare figure :global(:is(img, .picture)) {
    width: 100%;
    aspect-ratio: 16/9;
    margin: 0;
    border-radius: 0;
  }
  .top {
    clip-path: inset(0 0 0 var(--at));
  }
  figcaption {
    position: absolute;
    bottom: 12px;
    left: 12px;
    padding: 4px 12px;
    border-radius: 99px;
    background: #000000b8;
    color: #fff;
    font-size: 14px;
  }
  .top figcaption {
    left: auto;
    right: 12px;
  }
  .bar {
    position: absolute;
    inset-block: 0;
    left: var(--at);
    width: 4px;
    translate: -50%;
    background: #fff;
    box-shadow: 0 0 6px #0006;
    pointer-events: none;
  }
  .bar::after {
    content: '';
    position: absolute;
    top: 50%;
    left: 50%;
    width: 44px;
    height: 44px;
    translate: -50% -50%;
    border-radius: 50%;
    background: #fff
      url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='%23111' stroke-width='2'%3E%3Cpath d='M9 7l-5 5 5 5M15 7l5 5-5 5'/%3E%3C/svg%3E")
      center/24px no-repeat;
    box-shadow: 0 1px 6px #0007;
  }
  input {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    margin: 0;
    opacity: 0;
    cursor: ew-resize;
    touch-action: pan-y;
  }
  .compare:has(input:focus-visible) {
    outline: 3px solid var(--brand);
    outline-offset: 3px;
  }
  /* Without scripts nobody can move the handle, so both pictures stand side by side. */
  @media (scripting: none) {
    .compare {
      grid-template-columns: 1fr 1fr;
      gap: 12px;
    }
    .top {
      grid-area: 1/2;
      clip-path: none;
    }
    .bar,
    input {
      display: none;
    }
  }
</style>
