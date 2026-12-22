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
  const key = $derived(messageKey(block, page));
</script>

{#snippet message()}
  {#if block.image}{#await picture(block.image) then img}<img
        src={img.src}
        srcset={img.srcset}
        sizes={img.srcset && '480px'}
        loading={img.srcset ? 'lazy' : undefined}
        alt={o.alt || img.alt}
      />{:catch}<span></span>{/await}{/if}
  <div class="words">
    <h2>{block.heading}</h2>
    {#if block.text}<p>{block.text}</p>{/if}
    <Buttons {block} {page} {href} {follow} {editLink} />
  </div>
  <button class="close" data-close aria-label="Close message">
    <svg aria-hidden="true" viewBox="0 0 24 24" width="20" height="20">
      <path d="M6 6l12 12M18 6L6 18" stroke="currentColor" stroke-width="2" stroke-linecap="round" />
    </svg>
  </button>
{/snippet}

{#if editLink}
  <p class="note">Visitors see this popup after {o.wait ?? 8} seconds. It takes no space on the page.</p>
  <div class="box still">{@render message()}</div>
{:else}{#key key + JSON.stringify(o)}
    <dialog
      class="box"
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

<style>
  .box {
    width: min(calc(100vw - 32px), 480px);
    max-height: calc(100dvh - 32px);
    margin: auto;
    padding: 0;
    border: 0;
    border-radius: max(var(--round), 12px);
    overflow: auto;
    background: var(--paper);
    color: var(--ink-base);
    box-shadow: 0 24px 70px #00000059;
    font-size: 17px;
    line-height: 1.5;
    text-align: left;
  }
  .still {
    position: relative;
    width: auto;
    max-width: 480px;
    margin-block: 16px;
  }
  .box::backdrop {
    background: #000000a6;
  }
  .box img {
    display: block;
    width: 100%;
    height: auto;
    aspect-ratio: 16/9;
    object-fit: cover;
    margin: 0;
    border-radius: 0;
  }
  .words {
    padding: 28px;
  }
  h2 {
    margin: 0 40px 10px 0;
    font: var(--weight) 1.6em/1.15 var(--display);
  }
  p {
    margin: 0;
    white-space: pre-wrap;
  }
  .box .close {
    position: absolute;
    top: 10px;
    right: 10px;
    display: grid;
    place-items: center;
    width: 44px;
    height: 44px;
    min-height: 44px;
    padding: 0;
    border: 0;
    border-radius: 50%;
    background: var(--paper);
    color: var(--ink-base);
    cursor: pointer;
  }
  .note {
    margin: 0;
    padding: 6px 12px;
    font: 13px/1.4 system-ui;
    text-align: center;
    background: var(--selected);
    color: var(--link);
  }
</style>
