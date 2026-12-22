<script lang="ts">
  import Buttons from './Buttons.svelte';
  import { banner, phase, remaining } from './behaviors';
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
  const now = Date.now();
  const state = $derived(phase(o.from, o.until, now));
  // A changed message counts as a new one, so people who closed the old one see it.
  const key = $derived.by(() => {
    let n = 0;
    for (const c of block.heading + block.text + (o.until ?? '')) n = (n * 31 + c.charCodeAt(0)) | 0;
    return (o.shared ?? block.nodeId ?? page.id) + ':' + (n >>> 0).toString(36);
  });
  const date = (value: string) => new Date(value).toLocaleString([], { dateStyle: 'medium', timeStyle: 'short' });
  const run = (node: HTMLElement) => (editLink ? undefined : banner(node));
</script>

{#key key + JSON.stringify(o)}
  <aside
    class={'promo' + (editLink ? '' : (o.hide ?? []).map((d) => ' no-' + d.toLowerCase()).join(''))}
    class:stick={o.stick}
    aria-label={block.heading}
    data-banner
    data-key={key}
    data-from={o.from || undefined}
    data-until={o.until || undefined}
    data-again={o.again ?? 7}
    hidden={!editLink && state !== 'on'}
    use:run
  >
    <div class="message">
      <strong>{block.heading}</strong>
      {#if block.text}<span>{block.text}</span>{/if}
      {#if o.countdown && o.until}<span class="clock" data-clock role="timer">{remaining(o.until, now)}</span>{/if}
    </div>
    <Buttons {block} {page} {href} {follow} {editLink} />
    {#if o.dismiss}<button class="close" data-close aria-label="Close message" hidden={!editLink}>
        <svg aria-hidden="true" viewBox="0 0 24 24" width="20" height="20">
          <path d="M6 6l12 12M18 6L6 18" stroke="currentColor" stroke-width="2" stroke-linecap="round" />
        </svg>
      </button>{/if}
  </aside>
  {#if editLink && (state !== 'on' || o.hide?.length)}<p class="note">
      {#if state === 'waiting'}Visitors see this from {date(o.from!)}.{/if}
      {#if state === 'over'}Ended {date(o.until!)}. Visitors no longer see this.{/if}
      {#if o.hide?.length}Hidden on {o.hide.join(' and ').toLowerCase()}.{/if}
    </p>{/if}
{/key}

<style>
  .promo {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: center;
    gap: 6px 20px;
    position: relative;
    padding: 8px 52px 8px 16px;
    min-height: 60px;
    text-align: center;
    line-height: 1.4;
  }
  .promo[hidden],
  .promo:global([data-closed]) {
    display: none;
  }
  .message {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    align-items: baseline;
    gap: 2px 12px;
    min-width: 0;
  }
  strong {
    font: 700 1em/1.4 var(--body);
    margin: 0;
  }
  .clock {
    font-weight: 700;
    font-variant-numeric: tabular-nums;
  }
  .promo :global(.actions) {
    margin: 0;
  }
  .promo :global(.actions :is(a, button)) {
    min-height: 44px;
    padding: 6px 18px;
    font-size: 0.94em;
  }
  .close {
    position: absolute;
    right: 6px;
    top: 50%;
    translate: 0 -50%;
    display: grid;
    place-items: center;
    width: 44px;
    height: 44px;
    padding: 0;
    border: 0;
    background: none;
    color: inherit;
    cursor: pointer;
  }
  .close[hidden] {
    display: none;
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
