<script lang="ts">
  import { classMeta } from '#lib/plan.ts';

  let { cls }: { cls: string } = $props();
  const meta = $derived(classMeta(cls));
</script>

<span class="badge {meta.tone}" title={meta.description} data-class={meta.class}>{meta.label}</span>

<style>
  .badge {
    display: inline-block;
    padding: 5px 10px;
    border-radius: 24px;
    font-size: var(--text-xs);
    font-weight: var(--weight-medium);
    line-height: 1.2;
    white-space: nowrap;
  }
  .ok {
    background: var(--ok-bg);
    color: var(--ok-fg);
  }
  .warn {
    background: var(--warn-bg);
    color: var(--warn-fg);
  }
  .danger {
    background: var(--danger-bg);
    color: var(--danger-fg);
  }
</style>
