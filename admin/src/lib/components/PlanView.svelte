<script lang="ts">
  import type { PlanStep } from '#lib/api/index.ts';
  import { summarizePlan } from '#lib/plan.ts';
  import ClassBadge from './ClassBadge.svelte';

  let { plan }: { plan: PlanStep[] } = $props();
</script>

<div class="plan">
  <p class="mx-0 mt-0 mb-2 text-muted">{summarizePlan(plan)}</p>
  <ol class="m-0 grid list-none gap-3 p-0">
    {#each plan as step, i (i)}
      <li class="overflow-hidden rounded-md border border-line bg-panel" data-class={step.class}>
        <div class="flex items-center justify-between bg-page px-3 py-2">
          <span class="font-mono text-sm">{step.op || `step ${i + 1}`}</span>
          <ClassBadge cls={step.class} />
        </div>
        <pre class="m-0 overflow-x-auto p-3 whitespace-pre-wrap">{step.sql}</pre>
      </li>
    {/each}
  </ol>
</div>
