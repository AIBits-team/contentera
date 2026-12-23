<script lang="ts">
  import { sections } from './behaviors';
  import { menuParts } from './menu';
  import type { Block, WebPage } from './site';
  let { block, page, href, editing = false }: {
    block: Block;
    page: WebPage;
    href?: (id: string) => string;
    editing?: boolean;
  } = $props();
  const parts = $derived(menuParts(page).filter((b) => !block.settings?.omit?.includes(b.nodeId!)));
  function jump(e: MouseEvent & { currentTarget: HTMLElement }, id: string) {
    e.currentTarget
      .closest('.site')
      ?.querySelector('[data-node="' + id + '"]')
      ?.scrollIntoView({ behavior: 'smooth' });
  }
  const item =
    'site:flex-none site:max-w-[260px] site:overflow-hidden site:text-ellipsis site:whitespace-nowrap site:min-h-11 site:p-0 site:border-0 site:rounded-none site:bg-transparent site:text-inherit site:font-body site:font-[500] site:text-[1em]/[44px] site:no-underline site:cursor-pointer site:shadow-[inset_0_-2px_transparent] site:[&:is(:hover,[aria-current])]:shadow-[inset_0_-2px_currentColor]';
  const run = (node: HTMLElement) => (editing ? undefined : sections(node));
</script>

{#key parts.map((p) => p.nodeId).join()}
  <nav class="parts site:flex site:flex-nowrap site:gap-x-6.5 site:gap-y-1 site:overflow-x-auto site:[scrollbar-width:none] site:py-1" aria-label={block.heading} data-sections use:run>
    {#each parts as part (part.nodeId)}
      {#if href}<a class={item} href={'#' + part.nodeId} data-to={part.nodeId}>{part.heading}</a>
      {:else}<button class={item} data-to={part.nodeId} onclick={(e) => !editing && jump(e, part.nodeId!)}>{part.heading}</button>{/if}
    {:else}{#if editing}<small>Add sections with a heading below. Their names appear here.</small>{/if}{/each}
  </nav>
{/key}
