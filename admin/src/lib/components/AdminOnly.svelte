<script lang="ts">
  import Alert from '#lib/components/kit/Alert.svelte';
  import type { Snippet } from 'svelte';
  import { auth } from '#lib/stores/auth.svelte.ts';

  let { children }: { children: Snippet } = $props();
</script>

{#if auth.isAdmin}
  {@render children()}
{:else}
  <Alert tone="warn" testid="admin-only">
    <p>This page needs administrator access.</p>
  </Alert>
{/if}
