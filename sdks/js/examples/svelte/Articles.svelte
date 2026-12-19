<script lang="ts">
  import { contenteraStore } from '@contentera/client/svelte';
  import { posts } from '../posts';

  const articles = contenteraStore(posts('/api'));
</script>

<h1>Articles</h1>
{#if $articles.loading}
  <p role="status">Loading…</p>
{:else if $articles.error}
  <p role="alert">{$articles.error.message}</p>
{:else}
  <ul>{#each $articles.data as post (post.id)}<li>{post.title}</li>{/each}</ul>
{/if}
<button onclick={articles.refresh} disabled={$articles.loading}>Refresh</button>
