<!--
  Lines over time on one axis. Hover, or focus the chart and use the arrow keys, to read the values
  at a moment. Gaps in the data stay gaps. The caller draws the legend.
-->
<script lang="ts" module>
  export interface ChartLine {
    label: string;
    /** A CSS colour. */
    color: string;
    points: (number | null)[];
    /** Broken line, for series whose colours are close. */
    dashed?: boolean;
    /** Fill under the line (one line at most). */
    wash?: boolean;
    /** Background information, such as the period before. */
    quiet?: boolean;
  }
</script>

<script lang="ts">
  import { ceiling, paths, show, type Unit } from '#lib/monitoring.ts';

  interface Props {
    label: string;
    lines: ChartLine[];
    /** The time of each point. */
    times: string[];
    unit: Unit;
    /** A limit to draw across the chart. */
    limit?: number | null;
    limitText?: string;
    height?: number;
  }
  let { label, lines, times, unit, limit = null, limitText = '', height = 232 }: Props = $props();

  let at = $state<number | null>(null);
  const last = $derived(times.length - 1);
  const top = $derived(Math.max(0, ...lines.flatMap((l) => l.points.map((p) => p ?? 0))));
  // A limit far above the data would flatten it, so it is drawn only when it is near.
  const near = $derived(limit != null && limit > 0 && limit <= Math.max(top, 0.001) * 4);
  const max = $derived(unit === 'percent' && top <= 100 ? Math.min(100, ceiling(top)) : ceiling(Math.max(top, near ? (limit ?? 0) : 0)));
  const drawn = $derived(lines.map((l) => ({ ...l, ...paths(l.points, max) })));
  const ticks = $derived([0, 0.25, 0.5, 0.75, 1].map((f) => ({ y: 100 - f * 100, text: show(max * f, unit) })));
  const marks = $derived([0, 0.25, 0.5, 0.75, 1].map((f) => Math.round(f * last)));
  const left = $derived(at == null || last < 1 ? 0 : (at / last) * 100);

  function move(e: PointerEvent & { currentTarget: HTMLElement }) {
    const box = e.currentTarget.getBoundingClientRect();
    at = Math.max(0, Math.min(last, Math.round(((e.clientX - box.left) / box.width) * last)));
  }
  function key(e: KeyboardEvent) {
    const step = { ArrowLeft: -1, ArrowRight: 1 }[e.key];
    if (step) at = Math.max(0, Math.min(last, (at ?? last + (step < 0 ? 1 : 0)) + step));
    else if (e.key === 'Escape') at = null;
    else return;
    e.preventDefault();
  }
</script>

<div class="pt-3.5 pr-1 pl-14.5">
  <div
    class="relative touch-pan-y rounded-[4px]"
    style:height="{height}px"
    role="slider"
    tabindex="0"
    aria-label={label}
    aria-valuemin={0}
    aria-valuemax={last}
    aria-valuenow={at ?? last}
    aria-valuetext={`${times[at ?? last] ?? ''}: ${lines.map((l) => `${l.label} ${show(l.points[at ?? last], unit)}`).join(', ')}`}
    onpointermove={move}
    onpointerleave={() => (at = null)}
    onblur={() => (at = null)}
    onkeydown={key}
  >
    {#each ticks as k (k.y)}
      <div class="absolute inset-x-0 border-t border-line-soft" style:top="{k.y}%"><span class="absolute -top-2.25 right-full mr-2.5 text-xs leading-4.5 whitespace-nowrap text-muted tabular-nums">{k.text}</span></div>
    {/each}
    <svg class="absolute inset-0 size-full overflow-visible" viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true">
      {#each drawn as l (l.label)}
        {#if l.wash && l.points.every((p) => p != null)}
          <path d="{l.line}L100 100L0 100Z" fill={l.color} fill-opacity="0.1" />
        {/if}
      {/each}
      {#each drawn as l (l.label)}
        <path class="[&.dashed]:[stroke-dasharray:6_5] [&[stroke]]:fill-none [&[stroke]]:stroke-2 [&[stroke]]:[stroke-linecap:round] [&[stroke]]:[stroke-linejoin:round] [&[stroke]]:[vector-effect:non-scaling-stroke]" class:quiet={l.quiet} class:dashed={l.dashed} d={l.line || 'M0 0'} stroke={l.color} />
      {/each}
    </svg>
    {#each drawn as l (l.label)}
      {#each l.dots as d (d.x)}
        <span class="absolute -m-0.75 size-1.5 rounded-full" style:left="{d.x}%" style:top="{d.y}%" style:background={l.color}></span>
      {/each}
    {/each}
    {#if near}
      <div class="pointer-events-none absolute inset-x-0 border-t-[1.5px] border-dashed border-t-muted" style:top="{100 - ((limit ?? 0) / max) * 100}%"><span class="absolute bottom-0.75 left-1 rounded-[4px] bg-panel px-1 text-xs text-muted">{limitText}</span></div>
    {/if}
    {#if at != null}
      <div class="pointer-events-none absolute inset-y-0 border-l border-muted" style:left="{left}%"></div>
      <div class="pointer-events-none absolute top-2 z-2 ml-2.5 rounded-md border border-line-soft bg-panel px-3.5 py-2.5 text-sm whitespace-nowrap shadow-raised [&.flip]:-ml-2.5 [&.flip]:-translate-x-full" class:flip={left > 50} style:left="{left}%" aria-hidden="true">
        <div class="text-muted">{times[at]}</div>
        {#each lines as l (l.label)}
          <div class="flex items-center gap-2"><i class="h-0.5 w-3" style:background={l.color}></i><strong>{show(l.points[at], unit)}</strong><span class="text-muted">{l.label}</span></div>
        {/each}
      </div>
    {/if}
  </div>
  <div class="mt-2 flex justify-between text-xs text-muted tabular-nums" aria-hidden="true">
    {#each marks as i, n (n)}<span class="max-[700px]:even:hidden">{times[i] ?? ''}</span>{/each}
  </div>
</div>
