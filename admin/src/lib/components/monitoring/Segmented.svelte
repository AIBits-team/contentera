<!-- A row of choices of which one is on: the period, the area, the kind of log. -->
<script lang="ts" generics="T extends string">
  interface Props {
    label: string;
    options: readonly { id: T; label: string }[];
    value: T;
    onpick: (id: T) => void;
  }
  let { label, options, value, onpick }: Props = $props();
</script>

<div class="inline-flex flex-wrap gap-1 rounded-[24px] border border-line-soft bg-panel p-0.75" role="group" aria-label={label}>
  {#each options as o (o.id)}
    <button class="min-h-9 rounded-[24px] border-0 bg-transparent px-4 py-0 text-control font-medium whitespace-nowrap text-fg hover:not-disabled:bg-line-soft aria-pressed:bg-selected! aria-pressed:text-link" type="button" aria-pressed={o.id === value} onclick={() => onpick(o.id)}>{o.label}</button>
  {/each}
</div>
