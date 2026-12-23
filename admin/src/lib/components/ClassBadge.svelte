<script lang="ts">
  import { classMeta } from '#lib/plan.ts';

  let { cls }: { cls: string } = $props();
  const meta = $derived(classMeta(cls));
  const TONE = {
    ok: 'bg-ok-bg text-ok-fg',
    warn: 'bg-warn-bg text-warn-fg',
    danger: 'bg-danger-bg text-danger-fg'
  };
</script>

<span class="px-2.5 py-1.25 rounded-[24px] inline-block text-xs font-label leading-[1.2] whitespace-nowrap {TONE[meta.tone]}" title={meta.description} data-class={meta.class}>{meta.label}</span>
