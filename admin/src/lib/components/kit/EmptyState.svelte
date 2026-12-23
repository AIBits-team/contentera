<!-- What a list or page shows when it has nothing yet: what is missing and what to do next. -->
<script lang="ts">
  import type { Snippet } from 'svelte';
  import Icon from '../Icon.svelte';

  interface Props {
    title: string;
    description?: string;
    /** Usually one primary <Button>. */
    action?: Snippet;
    testid?: string;
  }

  let { title, description, action, testid }: Props = $props();
</script>

<div class="px-4 py-8 text-center text-md" data-testid={testid}>
  <span class="mb-3 inline-grid size-10 place-items-center rounded-full bg-selected text-link"><Icon name="empty" /></span>
  <p class="m-0 text-md font-semibold">{title}</p>
  {#if description}<p class="mx-0 mt-1 mb-0 text-balance text-muted">{description}</p>{/if}
  {#if action}<div class="mt-4">{@render action()}</div>{/if}
</div>
