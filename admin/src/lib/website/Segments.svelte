<!-- A few choices side by side, one of them pressed. -->
<script lang="ts" generics="T extends string">
  let { label, options, value, choose }: { label: string; options: readonly (readonly [T, string])[]; value: T; choose: (v: T) => void } = $props();
</script>

<div class="flex gap-1 rounded-pill bg-line-soft p-1" role="group" aria-label={label}>
  {#each options as [key, name] (key)}<button
      type="button"
      class="min-h-10 flex-1 rounded-pill border-0 bg-transparent px-2 py-1 text-sm text-fg-2 aria-pressed:bg-panel aria-pressed:text-link aria-pressed:shadow-card"
      aria-pressed={value === key}
      onclick={() => choose(key)}
    >
      {name}
    </button>{/each}
</div>
