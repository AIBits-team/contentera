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
  const run = (node: HTMLElement) => (editing ? undefined : sections(node));
</script>

{#key parts.map((p) => p.nodeId).join()}
  <nav class="parts" aria-label={block.heading} data-sections use:run>
    {#each parts as part (part.nodeId)}
      {#if href}<a href={'#' + part.nodeId} data-to={part.nodeId}>{part.heading}</a>
      {:else}<button data-to={part.nodeId} onclick={(e) => !editing && jump(e, part.nodeId!)}>{part.heading}</button>{/if}
    {:else}{#if editing}<small>Add sections with a heading below. Their names appear here.</small>{/if}{/each}
  </nav>
{/key}

<style>
  .parts {
    display: flex;
    flex-wrap: nowrap;
    gap: 4px 26px;
    overflow-x: auto;
    scrollbar-width: none;
    padding-block: 4px;
  }
  .parts :is(a, button) {
    flex: none;
    max-width: 260px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-height: 44px;
    padding: 0;
    border: 0;
    border-radius: 0;
    background: none;
    color: inherit;
    font: 500 1em/44px var(--body);
    text-decoration: none;
    cursor: pointer;
    box-shadow: inset 0 -2px transparent;
  }
  .parts :is(a, button):hover,
  .parts :is(a, button):global([aria-current]) {
    box-shadow: inset 0 -2px currentColor;
  }
</style>
