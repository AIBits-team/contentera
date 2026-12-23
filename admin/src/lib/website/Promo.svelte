<script lang="ts">
  import Buttons from './Buttons.svelte';
  import { banner, phase, remaining } from './behaviors';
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
  const now = Date.now();
  const state = $derived(phase(o.from, o.until, now));
  const key = $derived(messageKey(block, page));
  const date = (value: string) => new Date(value).toLocaleString([], { dateStyle: 'medium', timeStyle: 'short' });
  const run = (node: HTMLElement) => (editLink ? undefined : banner(node));
</script>

{#key key + JSON.stringify(o)}
  <aside
    class={'promo site:relative site:flex site:flex-wrap site:items-center site:justify-center site:gap-x-5 site:gap-y-1.5 site:min-h-15 site:py-2 site:pr-13 site:pl-4 site:text-center site:leading-[1.4] site:[&:is([hidden],[data-closed])]:hidden site:[&_.actions]:m-0 site:[&_.actions_:is(a,button)]:min-h-11 site:[&_.actions_:is(a,button)]:px-4.5 site:[&_.actions_:is(a,button)]:py-1.5 site:[&_.actions_:is(a,button)]:text-[0.94em]/[1.2]' + (editLink ? '' : (o.hide ?? []).map((d) => ' no-' + d.toLowerCase()).join(''))}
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
    <div class="site:flex site:flex-wrap site:justify-center site:items-baseline site:gap-x-3 site:gap-y-0.5 site:min-w-0">
      <strong class="site:m-0 site:font-body site:font-[700] site:text-[1em]/[1.4]">{block.heading}</strong>
      {#if block.text}<span>{block.text}</span>{/if}
      {#if o.countdown && o.until}<span class="site:font-[700] site:tabular-nums" data-clock role="timer">{remaining(o.until, now)}</span>{/if}
    </div>
    <Buttons {block} {page} {href} {follow} {editLink} />
    {#if o.dismiss}<button class="site:absolute site:right-1.5 site:top-1/2 site:-translate-y-1/2 site:grid site:place-items-center site:size-11 site:p-0 site:border-0 site:bg-transparent site:text-inherit site:cursor-pointer site:[&[hidden]]:hidden" data-close aria-label="Close message" hidden={!editLink}>
        <svg aria-hidden="true" viewBox="0 0 24 24" width="20" height="20">
          <path d="M6 6l12 12M18 6L6 18" stroke="currentColor" stroke-width="2" stroke-linecap="round" />
        </svg>
      </button>{/if}
  </aside>
  {#if editLink && (state !== 'on' || o.hide?.length)}<p class="site:m-0 site:px-3 site:py-1.5 site:font-[system-ui] site:text-[13px]/[1.4] site:text-center site:bg-(--color-selected) site:text-(--color-link)">
      {#if state === 'waiting'}Visitors see this from {date(o.from!)}.{/if}
      {#if state === 'over'}Ended {date(o.until!)}. Visitors no longer see this.{/if}
      {#if o.hide?.length}Hidden on {o.hide.join(' and ').toLowerCase()}.{/if}
    </p>{/if}
{/key}
