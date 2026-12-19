<script lang="ts">
  import { modeOf } from '#lib/collection-mode.ts';
  import type { Collection } from '#lib/api/index.ts';

  interface Props {
    collections: readonly Collection[];
    source: string;
    links: readonly { name: string; target: string; kind: string }[];
    connect?: (source: string, target: string) => void;
    focusCollection?: (name: string) => void;
  }
  let { collections, source, links, connect, focusCollection }: Props = $props();
  let search = $state('');
  const available = $derived(collections.filter(c => modeOf(c) === 'typed' && c.name !== source));
  const targets = $derived(available.filter(c => c.name.includes(search.trim().toLowerCase()))
    .map(c => ({ ...c, matches: links.filter(l => l.target === c.name) })));
  const height = $derived(Math.max(240, targets.length * 110));
  let canvas = $state<HTMLDivElement>()!;
  let selected = $state('');
  let hover = $state('');
  let drag = $state<{ name: string; x: number; y: number; startX: number; startY: number; moved: boolean } | null>(null);

  function clear() {
    drag = null;
    hover = selected = '';
  }

  function choose(name: string) {
    if (selected && selected !== name) {
      connect?.(selected, name);
      clear();
    } else selected = selected ? '' : name;
  }

  function start(event: PointerEvent, name: string) {
    if (!event.isPrimary || event.button !== 0) return;
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    const rect = canvas.getBoundingClientRect();
    const x = event.clientX - rect.left;
    const y = event.clientY - rect.top;
    drag = { name, x, y, startX: x, startY: y, moved: false };
  }

  function move(event: PointerEvent) {
    if (!drag || !event.isPrimary) return;
    const rect = canvas.getBoundingClientRect();
    drag.x = event.clientX - rect.left;
    drag.y = event.clientY - rect.top;
    if (Math.hypot(drag.x - drag.startX, drag.y - drag.startY) > 5) drag.moved = true;
    hover = document.elementFromPoint(event.clientX, event.clientY)?.closest<HTMLElement>('[data-node]')?.dataset.node ?? '';
  }

  function release(event: PointerEvent) {
    if (!drag || !event.isPrimary) return;
    move(event);
    if (drag.moved) {
      if (hover && hover !== drag.name) connect?.(drag.name, hover);
      clear();
    } else {
      choose(drag.name);
      drag = null;
      hover = '';
    }
  }
</script>

{#snippet handle(name: string)}
  <button type="button" class="handle" aria-label="Connect from {name}" aria-pressed={selected === name}
    onpointerdown={e => start(e,name)} onpointermove={move} onpointerup={release}
    onpointercancel={clear} onclick={e => { if (!e.detail) choose(name); }}>+</button>
{/snippet}

<div class="map">
  <div class="guide">
    <h2>Relationship map</h2>
    <span>━ Just one</span><span class="many">┄ Multiple</span>
  </div>
  {#if connect}
    <p aria-live="polite">
      {#if selected}
        Choose where to connect {selected}. <button type="button" onclick={clear}>Cancel</button>
      {:else}
        Drag the + onto another card, or select + and then the destination. Only typed collections can connect.
      {/if}
    </p>
  {/if}
  {#if available.length > 5}
    <label>Find a collection <input type="search" bind:value={search} placeholder="Filter cards" /></label>
  {/if}
  {#if targets.length}
    <div class="scroll">
      <div class="canvas" bind:this={canvas} style:height={height + 'px'}>
        <svg aria-hidden="true" width="100%" height={height} viewBox="0 0 1000 {height}" preserveAspectRatio="none">
          {#each targets as target,i (target.name)}
            {@const matches = target.matches}
            {#each matches as link,j (j)}
              {@const end = i*110 + 55 + (j-(matches.length-1)/2)*Math.min(12,50/matches.length)}
              <path class:multiple={link.kind === 'many_to_many'} d="M 280 {height/2} C 480 {height/2},520 {end},720 {end}"/>
            {/each}
          {/each}
        </svg>
        <div class="node origin" data-node={source} class:active={selected === source || hover === source}>
          {#if selected && selected !== source}
            <button type="button" onclick={() => choose(source)}>{source}</button>
          {:else}<strong>{source}</strong>{/if}
          <small>{links.length} outgoing</small>
          {#if connect}{@render handle(source)}{/if}
        </div>
        {#each targets as target,i (target.name)}
          {@const matches = target.matches}
          <div class="node target" data-node={target.name} style:top={i*110+55+'px'}
            class:active={selected === target.name || hover === target.name}>
            {#if selected || focusCollection}
              <button class="title" type="button" onclick={() => {
                if (selected) choose(target.name);
                else focusCollection?.(target.name);
              }}>{target.name}</button>
            {:else}<strong>{target.name}</strong>{/if}
            <small>{target.fields.length} fields</small>
            {#if focusCollection && connect}{@render handle(target.name)}{/if}
            {#if matches.length}
              <div class="labels">
                {#each matches as link,j (j)}
                  <span class:many={link.kind === 'many_to_many'}>{link.name} · {link.kind === 'many_to_many' ? 'multiple' : 'one'}</span>
                {/each}
              </div>
            {/if}
          </div>
        {/each}
        {#if drag?.moved}
          <svg aria-hidden="true" width="100%" height={height}>
            <line x1={drag.startX} y1={drag.startY} x2={drag.x} y2={drag.y}/>
          </svg>
        {/if}
      </div>
    </div>
  {:else if available.length}
    <p>No matching cards. Clear your search to see all collections.</p>
  {:else}
    <p>Add a second typed collection to draw a connection.</p>
  {/if}
  {#each links.filter(l => l.target === source) as link,i (i)}
    <p>↻ {link.name} links back to {source} ({link.kind === 'many_to_many' ? 'multiple' : 'one'})</p>
  {/each}
</div>

<style>
  .map { min-width:0; padding:16px; border:1px solid var(--border); border-radius:14px; background:var(--surface) }
  .guide { display:flex; flex-wrap:wrap; gap:14px; color:var(--accent) }
  .guide h2 { font-size:var(--text-md); margin:0; margin-right:auto; color:var(--text) }
  p,small { color:var(--text-muted); font-size:var(--text-sm) }
  .scroll { overflow:auto; margin-top:12px; background:radial-gradient(var(--border) 1px,transparent 1px) 0 0/16px 16px }
  .canvas { min-width:570px; position:relative }
  svg { position:absolute; inset:0; pointer-events:none; stroke:var(--accent); stroke-width:2; fill:none }
  .multiple { stroke:light-dark(#08765a,#60dbb4); stroke-dasharray:6 4 }
  .many { color:light-dark(#08765a,#60dbb4) }
  .node { position:absolute; width:26%; transform:translateY(-50%); background:var(--surface); border:1px solid var(--border); border-radius:13px; padding:14px 20px; display:grid; gap:5px; box-shadow:0 5px 16px #19204010 }
  .node strong,.node button:not(.handle) { overflow:hidden; text-overflow:ellipsis; white-space:nowrap }
  .origin { top:50%; left:2%; border-color:var(--accent) }
  .target { right:2% }
  .active { outline:3px solid var(--accent) }
  .title { border:none; padding:0; text-align:left; background:none; font-weight:600 }
  .handle { position:absolute; right:-15px; top:calc(50% - 15px); width:30px; height:30px; padding:0; border-radius:50%; background:var(--accent); color:var(--accent-contrast); cursor:crosshair; touch-action:none; font-size:20px }
  .handle:hover:not(:disabled) { background:var(--accent); filter:brightness(1.1) }
  .target .handle { left:-15px }
  .labels { position:absolute; right:115%; width:78%; top:50%; transform:translateY(-50%); max-height:90px; overflow:auto; color:var(--accent); font-size:var(--text-sm); text-align:center; background:var(--surface); border-radius:8px; overflow-wrap:anywhere }
  .labels span { display:block; padding:4px }
</style>
