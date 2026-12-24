<!-- The AI providers to choose from, one row each. -->
<script lang="ts">
  import { CHOICES, type Choice } from '#lib/ai-models.ts';
  import { noSignIn } from '#lib/ai-sign-in.ts';
  import { Badge } from '#lib/components/kit/index.ts';
  import Icon from '#lib/components/Icon.svelte';

  /** Without `keys`, only those that need none can be chosen. */
  let { keys, found, onchoose }: { keys: boolean; found: number; onchoose: (choice: Choice) => void } = $props();
</script>

<ul class="m-0 list-none p-0">
  {#each CHOICES as c (c.id)}
    {@const closed = c.id === 'chatgpt' ? noSignIn(c.id) : null}
    <li class="border-t border-line-soft">
      <button
        type="button"
        disabled={!!closed || (!keys && !!(c.site || c.signIn))}
        class="flex min-h-15 w-full items-center gap-3 rounded-none border-0 bg-transparent px-0 py-2.5 text-left"
        onclick={() => onchoose(c)}
      >
        <span class="min-w-0 flex-1">
          <span class="block text-field font-label">{c.name}</span>
          <span class="mt-0.5 block text-sm font-normal text-muted">
            {c.id === 'ollama' && found ? `Running on this server with ${found} ${found === 1 ? 'model' : 'models'}. No charge.` : (closed ?? c.text)}
          </span>
        </span>
        {#if c.id === 'ollama' && found}<Badge tone="ok">Found</Badge>{/if}
        <span class="text-muted"><Icon name="chevron-right" size={18} /></span>
      </button>
    </li>
  {/each}
</ul>
