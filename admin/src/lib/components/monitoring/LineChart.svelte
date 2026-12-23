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

<div class="chart">
  <div
    class="plot"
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
      <div class="gridline" style:top="{k.y}%"><span>{k.text}</span></div>
    {/each}
    <svg viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true">
      {#each drawn as l (l.label)}
        {#if l.wash && l.points.every((p) => p != null)}
          <path d="{l.line}L100 100L0 100Z" fill={l.color} fill-opacity="0.1" />
        {/if}
      {/each}
      {#each drawn as l (l.label)}
        <path class:quiet={l.quiet} class:dashed={l.dashed} d={l.line || 'M0 0'} stroke={l.color} />
      {/each}
    </svg>
    {#each drawn as l (l.label)}
      {#each l.dots as d (d.x)}
        <span class="dot" style:left="{d.x}%" style:top="{d.y}%" style:background={l.color}></span>
      {/each}
    {/each}
    {#if near}
      <div class="limit" style:top="{100 - ((limit ?? 0) / max) * 100}%"><span>{limitText}</span></div>
    {/if}
    {#if at != null}
      <div class="cross" style:left="{left}%"></div>
      <div class="tip" class:flip={left > 50} style:left="{left}%" aria-hidden="true">
        <div class="muted">{times[at]}</div>
        {#each lines as l (l.label)}
          <div class="row"><i style:background={l.color}></i><strong>{show(l.points[at], unit)}</strong><span class="muted">{l.label}</span></div>
        {/each}
      </div>
    {/if}
  </div>
  <div class="times" aria-hidden="true">
    {#each marks as i, n (n)}<span>{times[i] ?? ''}</span>{/each}
  </div>
</div>

<style>
  .chart { padding:14px 4px 0 58px; }
  .plot { position:relative; border-radius:4px; touch-action:pan-y; }
  .gridline { position:absolute; left:0; right:0; border-top:1px solid var(--border-soft); }
  .gridline span { position:absolute; right:100%; top:-9px; margin-right:10px; font-size:.75rem; line-height:18px; color:var(--text-muted); white-space:nowrap; font-variant-numeric:tabular-nums; }
  svg { position:absolute; inset:0; width:100%; height:100%; overflow:visible; }
  svg path[stroke] { fill:none; stroke-width:2; stroke-linejoin:round; stroke-linecap:round; vector-effect:non-scaling-stroke; }
  svg path.dashed { stroke-dasharray:6 5; }
  .dot { position:absolute; width:6px; height:6px; margin:-3px; border-radius:50%; }
  .limit { position:absolute; left:0; right:0; border-top:1.5px dashed var(--text-muted); pointer-events:none; }
  .limit span { position:absolute; left:4px; bottom:3px; font-size:.75rem; color:var(--text-muted); background:var(--surface); padding:0 4px; border-radius:4px; }
  .cross { position:absolute; top:0; bottom:0; border-left:1px solid var(--text-muted); pointer-events:none; }
  .tip { position:absolute; top:8px; margin-left:10px; padding:10px 14px; background:var(--surface); border:1px solid var(--border-soft); border-radius:var(--radius-2); box-shadow:var(--shadow-raised); font-size:var(--text-sm); white-space:nowrap; pointer-events:none; z-index:2; }
  .tip.flip { transform:translateX(-100%); margin-left:-10px; }
  .row { display:flex; align-items:center; gap:8px; }
  .row i { width:12px; height:2px; }
  .times { display:flex; justify-content:space-between; margin-top:8px; font-size:.75rem; color:var(--text-muted); font-variant-numeric:tabular-nums; }
  @media (max-width:700px) { .times span:nth-child(even) { display:none; } }
</style>
