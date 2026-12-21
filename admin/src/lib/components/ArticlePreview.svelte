<script lang="ts">
  import { onMount } from 'svelte';
  import { api, describeError, type Item } from '#lib/api/index.ts';
  import Reading from '#lib/studio/Reading.svelte';
  import { isRich } from '#lib/studio/content.ts';
  import '#lib/studio/prose.css';
  import Dialog from './kit/Dialog.svelte';

  let { collection, id, href, close }: {
    collection: string; id: string; href: string; close: () => void;
  } = $props();
  let item = $state<Item>();
  let error = $state('');
  onMount(() => {
    api.getItem(collection, id).then(result => item = result).catch(e => error = describeError(e));
  });
  const paragraphs = $derived(['summary','story','body','content']
    .map(key => item?.[key]).filter((v): v is string => typeof v === 'string' && !!v.trim()));
</script>

<Dialog open size="lg" title="Quick view" onclose={close}>
  {#if error}<p role="alert">{error}</p>
  {:else if !item}<p role="status">Loading…</p>
  {:else}
    <article>
      <h3>{item.title || 'Untitled'}</h3>
      {#each paragraphs as text,i (i)}
        {#if isRich(text)}<Reading value={text}/>{:else}<p class:summary={text === item.summary}>{text}</p>{/if}
      {:else}<p>No article text to display.</p>{/each}
    </article>
  {/if}
  {#snippet footer()}
    <button onclick={close}>Back to list</button>
    <a class="button primary" {href}>Edit article</a>
  {/snippet}
</Dialog>

<style>
  article { max-width:62ch; margin:0 auto; padding:18px 0; overflow-wrap:anywhere }
  h3 { font-size:1.8rem; letter-spacing:-.03em }
  p { white-space:pre-wrap; line-height:1.8 }
  .summary { color:var(--text-muted); font-size:1.1rem }
</style>
