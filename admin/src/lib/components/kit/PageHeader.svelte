<!-- The top of a screen: the one <h1>, an optional line under it, and the page's actions. -->
<script lang="ts">
  import type { Snippet } from 'svelte';

  let { title, description, actions }: { title: string; description?: string; actions?: Snippet } = $props();
</script>

<div class="page-title">
  <div>
    <h1>{title}</h1>
    {#if description}<p class="mx-0 mt-2 mb-0 text-muted">{description}</p>{/if}
  </div>
  {#if actions}<div class="actions">{@render actions()}</div>{/if}
</div>
