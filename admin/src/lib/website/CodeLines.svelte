<!-- Code to read. With `before`, lines that are new or gone since then are marked. -->
<script lang="ts">
  import { compareCode } from './snippets';
  let { name, code, before = code }: { name: string; code: string; before?: string } = $props();
  const lines = $derived(compareCode(before, code));
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex (it scrolls, so the keyboard must reach it) -->
<pre
  class="m-0 max-h-80 overflow-auto rounded-md bg-page p-3 font-mono text-sm whitespace-pre-wrap wrap-anywhere"
  tabindex="0"
  role="region"
  aria-label={'Code of ' + name}>{#each lines as l, i (i)}{#if l.change === 'added'}<ins class="block bg-ok-bg text-ok-fg no-underline">+ {l.text}</ins>{:else if l.change}<del class="block bg-warn-bg text-warn-fg">- {l.text}</del>{:else}<span class="block">{l.text || ' '}</span>{/if}{/each}</pre>
