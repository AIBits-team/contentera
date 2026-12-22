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

<div class="segmented" role="group" aria-label={label}>
  {#each options as o (o.id)}
    <button type="button" aria-pressed={o.id === value} onclick={() => onpick(o.id)}>{o.label}</button>
  {/each}
</div>

<style>
  .segmented { display:inline-flex; flex-wrap:wrap; gap:4px; padding:3px; border-radius: 24px; background:var(--surface); border:1px solid var(--border-soft); }
  button { min-height:36px; padding:0 16px; border:0; border-radius: 24px; background:transparent; color:var(--text); font-size:var(--text-control); font-weight:500; white-space:nowrap; }
  button[aria-pressed='true'] { background:var(--selected); color:var(--link); }
</style>
