<!-- What a content page or its list is, beside the Storyboard. -->
<script lang="ts">
  import { displayNameOf } from '#lib/collection-name.ts';
  import { api, type Schema } from '../api';
  import Icon from '../components/Icon.svelte';
  import type { WebPage } from './site';
  let { page, pages, count, error, edit, change, refresh }: {
    page: WebPage;
    pages: WebPage[];
    count?: number;
    error?: string;
    edit: () => void;
    change: () => void;
    refresh: () => void;
  } = $props();
  const e = $derived(page.entries!);
  let schema = $state.raw<Schema | null>(null);
  api.getSchema().then((s) => (schema = s), () => {});
  const name = $derived(displayNameOf(e.source, schema?.collections));
  const label = (text: string) => text.charAt(0).toUpperCase() + text.slice(1).replaceAll('_', ' ');
  const facts = $derived([
    ['Address', page.path],
    ['Order', e.order === 'title' ? 'A to Z' : 'Newest first'],
    ['List', pages.find((p) => p.id === e.list)?.path ?? 'None'],
    ['Categories', e.topics && e.topic ? label(e.topic) : 'None'],
    ['RSS feed', e.feed ? 'On' : 'Off']
  ]);
  const wide = 'mx-0 my-1.25 w-full text-sm wrap-anywhere whitespace-normal';
</script>

<p class="mx-0 mt-0 mb-4 text-sm text-muted">
  {#if error}{error}
  {:else}{count === undefined ? 'Pages' : count === 1 ? '1 page' : count.toLocaleString('en') + ' pages'} from the collection {name}. They share this design.{/if}
</p>
<button class={['primary', wide]} onclick={edit}>Edit design</button>
<dl class="mx-0 my-4 border-t border-line-soft text-sm">
  {#each facts as [term, value] (term)}
    <div class="flex justify-between gap-3 border-b border-line-soft py-2.5"><dt class="flex-none text-muted">{term}</dt><dd class="m-0 min-w-0 text-right wrap-anywhere">{value}</dd></div>
  {/each}
</dl>
<button class={wide} onclick={change}>Change setup</button>
<hr class="mx-0 my-4.5 border-x-0 border-t border-b-0 border-t-line-soft" />
<strong>Entries</strong>
<p class="text-sm text-muted">Write and publish entries in Content, as before.</p>
<a class={['button', wide]} href={'/content/' + e.source} target="_blank"><Icon name="external" size={16} />Open {name}</a>
<button class={wide} onclick={refresh}>{error ? 'Try again' : 'Load new entries'}</button>
