<script lang="ts">
  import { actionsFor, address } from './buttons';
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
  const actions = $derived(actionsFor(block, page));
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
  <div class="actions">
    {#each actions as a, i (i)}
      {#if href}<a class:outline={a.outline} href={address(a, href)}>{a.label}</a>
      {:else}<button class:outline={a.outline} title={a.kind === 'page' ? undefined : a.to} onclick={(e) => press(e, a)}>
          {a.label}
        </button>{/if}
    {/each}
  </div>
{/if}

<style>
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 12px;
    margin-top: 28px;
    justify-content: var(--alignment, flex-start);
  }
  a,
  button {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-height: 48px;
    padding: 10px 24px;
    font: 600 1rem/1.2 var(--body);
    text-align: center;
    text-decoration: none;
    cursor: pointer;
    background: var(--brand);
    color: var(--onbrand);
    border: 1.5px solid var(--brand);
    border-radius: min(var(--round), 24px);
  }
  .outline {
    background: transparent;
    color: inherit;
    border-color: currentColor;
  }
  a:hover,
  button:hover {
    filter: brightness(1.08);
  }
</style>
