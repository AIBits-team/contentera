<script lang="ts">
  import { actionsFor, address } from './buttons';
  import type { Block, WebPage } from './site';
  let {
    block,
    page,
    href,
    follow,
    editLink,
    own,
    part
  }: {
    block: Block;
    page: WebPage;
    href?: (id: string) => string;
    follow?: (id: string) => void;
    editLink?: (i: number) => void;
    /** The class with the owner's styles for this button. */
    own?: string;
    /** Marks the button for scripts. */
    part?: string;
  } = $props();
  const actions = $derived(actionsFor(block, page));
  const shape =
    'site:inline-flex site:items-center site:justify-center site:min-h-12 site:px-6 site:py-2.5 site:border-[1.5px] site:rounded-button site:font-body site:font-[600] site:text-[1rem]/[1.2] site:text-center site:no-underline site:cursor-pointer site:hover:brightness-108 ';
  const solid = shape + 'site:bg-brand site:text-on-brand site:border-brand site:outlines:bg-transparent site:outlines:text-inherit site:outlines:border-current';
  const outlined = shape + 'outlined site:bg-transparent site:text-inherit site:border-current';
  function press(e: MouseEvent & { currentTarget: HTMLElement }, a: (typeof actions)[number]) {
    if (editLink) {
      if (a.link !== undefined) editLink(a.link);
    } else if (a.kind === 'page') follow?.(a.to);
    else if (a.kind === 'section')
      e.currentTarget
        .closest('.site')
        ?.querySelector('[data-node="' + a.to + '"]')
        ?.scrollIntoView({ behavior: 'smooth' });
  }
</script>

{#if actions.length}
  <div class="actions site:flex site:flex-wrap site:gap-3 site:mt-7 site:[justify-content:var(--alignment,flex-start)]">
    {#each actions as a, i (i)}
      {#if href}<a class={[a.outline ? outlined : solid, own]} data-part={part} href={address(a, href)}>{a.label}</a>
      {:else}<button class={[a.outline ? outlined : solid, own]} title={a.kind === 'page' ? undefined : a.to} onclick={(e) => press(e, a)}>
          {a.label}
        </button>{/if}
    {/each}
  </div>
{/if}
