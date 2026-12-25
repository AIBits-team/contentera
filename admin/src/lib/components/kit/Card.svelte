<!--
  A panel on the page: static content with an optional heading and header action, or one whole
  button when `interactive`. An interactive card is a single control with one accessible name, so
  nothing interactive belongs inside it.
-->
<script lang="ts">
  import type { Snippet } from 'svelte';
  import type { HTMLButtonAttributes } from 'svelte/elements';

  type Props = {
    /** Panel heading. A real h2 on a static card, so the page outline stays right. */
    title?: string;
    /** Action in the header of a static card, such as "View all". */
    action?: Snippet;
    /** The whole card becomes one button and lifts on hover. */
    interactive?: boolean;
    children?: Snippet;
    testid?: string;
  } & Omit<HTMLButtonAttributes, 'children' | 'title'>;

  let { title, action, interactive = false, children, testid, class: extra = '', ...rest }: Props = $props();
</script>

{#if interactive}
  <button
    type="button"
    class="block w-full rounded-lg bg-panel p-4 text-left text-md text-fg shadow-card transition-shadow hover:shadow-raised sm:p-6 {extra}"
    data-testid={testid}
    {...rest}
  >
    {#if title}<span class="mb-3 block text-lg font-semibold tracking-heading">{title}</span>{/if}
    {@render children?.()}
  </button>
{:else}
  <div class="rounded-lg bg-panel p-4 shadow-card sm:p-6 {extra}" data-testid={testid}>
    {#if title || action}
      <div class="mb-3 flex min-h-11 items-center justify-between gap-2">
        {#if title}<h2 class="m-0">{title}</h2>{/if}
        {@render action?.()}
      </div>
    {/if}
    {@render children?.()}
  </div>
{/if}
