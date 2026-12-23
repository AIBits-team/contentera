<script lang="ts">
  import { onMount } from 'svelte';
  import { api, describeError, type Item } from '#lib/api/index.ts';
  import Reading from '#lib/studio/Reading.svelte';
  import { isRich } from '#lib/studio/content.ts';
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
  {#if error}<p class="leading-[1.8] whitespace-pre-wrap" role="alert">{error}</p>
  {:else if !item}<p class="leading-[1.8] whitespace-pre-wrap" role="status">Loading…</p>
  {:else}
    <article class="mx-auto max-w-[62ch] py-4.5 wrap-anywhere">
      <h3 class="text-[1.8rem] tracking-heading">{item.title || 'Untitled'}</h3>
      {#each paragraphs as text,i (i)}
        {#if isRich(text)}<Reading value={text}/>{:else}<p class="leading-[1.8] whitespace-pre-wrap [&.summary]:text-[1.1rem] [&.summary]:text-muted" class:summary={text === item.summary}>{text}</p>{/if}
      {:else}<p class="leading-[1.8] whitespace-pre-wrap">No article text to display.</p>{/each}
    </article>
  {/if}
  {#snippet footer()}
    <button onclick={close}>Back to list</button>
    <a class="button primary" {href}>Edit article</a>
  {/snippet}
</Dialog>
