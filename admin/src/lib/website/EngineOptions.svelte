<!-- The two ways to build a website, as a choice. -->
<script module lang="ts">
  export const engines = [
    {
      id: 'svelte',
      name: 'Svelte',
      best: 'Best for company websites, landing pages and campaigns.',
      note: 'Every website starts with this one.'
    },
    {
      id: 'astro',
      name: 'Astro',
      best: 'Best for websites with a lot of content. Each entry of a collection can have its own page.',
      note: 'Tabs, countdowns and content lists load their code only when visitors reach them.'
    }
  ] as const;
  export type EngineId = (typeof engines)[number]['id'];
</script>

<script lang="ts">
  let { picked = $bindable(), notes = true, needed = false }: { picked: EngineId; notes?: boolean; /** Only Astro can be used. */ needed?: boolean } = $props();
</script>

<div class="grid gap-3" role="radiogroup" aria-label="Website engine">
  {#each engines as e (e.id)}
    <label class="flex cursor-pointer gap-3 rounded-lg border border-line p-4 text-md text-fg has-checked:border-accent has-checked:bg-selected has-disabled:cursor-default has-disabled:text-muted">
      <input class="mt-0.5 size-5 flex-none" type="radio" name="engine" value={e.id} disabled={needed && e.id !== 'astro'} bind:group={picked} />
      <span>
        <b class="font-label">{e.name}</b>
        <span class="block text-sm font-normal text-fg-2">{e.best}</span>
        {#if notes}<span class="block text-sm font-normal text-fg-2">{e.note}</span>{/if}
      </span>
    </label>
  {/each}
</div>
