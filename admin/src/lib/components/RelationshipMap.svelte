<script lang="ts">
  import { displayName, displayNameOf } from '#lib/collection-name.ts';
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
  const targets = $derived(available.filter(c => (displayName(c) + ' ' + c.name).toLowerCase().includes(search.trim().toLowerCase()))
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

  const graphicClass = 'pointer-events-none absolute inset-0 fill-none stroke-link stroke-2';
</script>

{#snippet handle(name: string)}
  <button type="button" class="absolute top-[calc(50%_-_15px)] -right-3.75 size-7.5 cursor-crosshair touch-none rounded-full bg-accent p-0 text-[20px] text-on-accent hover:not-disabled:bg-accent hover:not-disabled:[filter:brightness(1.1)] [.target_&]:-left-3.75" aria-label="Connect from {name}" aria-pressed={selected === name}
    onpointerdown={e => start(e,name)} onpointermove={move} onpointerup={release}
    onpointercancel={clear} onclick={e => { if (!e.detail) choose(name); }}>+</button>
{/snippet}

<div class="min-w-0 rounded-[14px] border border-line bg-panel p-4">
  <div class="flex flex-wrap gap-3.5 text-link">
    <h2 class="my-0 mr-auto ml-0 text-md text-fg">Relationship map</h2>
    <span>━ Just one</span><span class="many text-chart-3">┄ Multiple</span>
  </div>
  {#if connect}
    <p class="text-sm text-muted" aria-live="polite">
      {#if selected}
        Choose where to connect {displayNameOf(selected, collections)}. <button type="button" onclick={clear}>Cancel</button>
      {:else}
        Drag the + onto another card, or select + and then the destination. Only typed collections can connect.
      {/if}
    </p>
  {/if}
  {#if available.length > 5}
    <label>Find a collection <input type="search" bind:value={search} placeholder="Filter cards" /></label>
  {/if}
  {#if targets.length}
    <div class="mt-3 overflow-auto [background:radial-gradient(var(--color-line)_1px,transparent_1px)_0_0/16px_16px]">
      <div class="canvas relative min-w-142.5" bind:this={canvas} style:height={height + 'px'}>
        <svg class={graphicClass} aria-hidden="true" width="100%" height={height} viewBox="0 0 1000 {height}" preserveAspectRatio="none">
          {#each targets as target,i (target.name)}
            {@const matches = target.matches}
            {#each matches as link,j (j)}
              {@const end = i*110 + 55 + (j-(matches.length-1)/2)*Math.min(12,50/matches.length)}
              <path class="[&.multiple]:stroke-chart-3 [&.multiple]:[stroke-dasharray:6_4]" class:multiple={link.kind === 'many_to_many'} d="M 280 {height/2} C 480 {height/2},520 {end},720 {end}"/>
            {/each}
          {/each}
        </svg>
        <div class="node absolute top-1/2 left-[2%] grid w-[26%] -translate-y-1/2 gap-1.25 rounded-[13px] border border-accent bg-panel px-5 py-3.5 shadow-[0_5px_16px_#19204010] [&.active]:outline-3 [&.active]:outline-link" data-node={source} class:active={selected === source || hover === source}>
          {#if selected && selected !== source}
            <button class="truncate" type="button" onclick={() => choose(source)}>{displayNameOf(source, collections)}</button>
          {:else}<strong class="truncate">{displayNameOf(source, collections)}</strong>{/if}
          <small class="text-sm text-muted">{links.length} outgoing</small>
          {#if connect}{@render handle(source)}{/if}
        </div>
        {#each targets as target,i (target.name)}
          {@const matches = target.matches}
          <div class="node target absolute right-[2%] grid w-[26%] -translate-y-1/2 gap-1.25 rounded-[13px] border border-line bg-panel px-5 py-3.5 shadow-[0_5px_16px_#19204010] [&.active]:outline-3 [&.active]:outline-link" data-node={target.name} style:top={i*110+55+'px'}
            class:active={selected === target.name || hover === target.name}>
            {#if selected || focusCollection}
              <button class="truncate border-0 bg-transparent p-0 text-left font-semibold hover:not-disabled:bg-line-soft" type="button" onclick={() => {
                if (selected) choose(target.name);
                else focusCollection?.(target.name);
              }}>{displayName(target)}</button>
            {:else}<strong class="truncate">{displayName(target)}</strong>{/if}
            <small class="text-sm text-muted">{target.fields.length} fields</small>
            {#if focusCollection && connect}{@render handle(target.name)}{/if}
            {#if matches.length}
              <div class="absolute top-1/2 right-[115%] max-h-22.5 w-[78%] -translate-y-1/2 overflow-auto rounded-sm bg-panel text-center text-sm wrap-anywhere text-link">
                {#each matches as link,j (j)}
                  <span class="block p-1 [&.many]:text-chart-3" class:many={link.kind === 'many_to_many'}>{link.name} · {link.kind === 'many_to_many' ? 'multiple' : 'one'}</span>
                {/each}
              </div>
            {/if}
          </div>
        {/each}
        {#if drag?.moved}
          <svg class={graphicClass} aria-hidden="true" width="100%" height={height}>
            <line x1={drag.startX} y1={drag.startY} x2={drag.x} y2={drag.y}/>
          </svg>
        {/if}
      </div>
    </div>
  {:else if available.length}
    <p class="text-sm text-muted">No matching cards. Clear your search to see all collections.</p>
  {:else}
    <p class="text-sm text-muted">Add a second typed collection to draw a connection.</p>
  {/if}
  {#each links.filter(l => l.target === source) as link,i (i)}
    <p class="text-sm text-muted">{link.name} links back to {source} ({link.kind === 'many_to_many' ? 'multiple' : 'one'})</p>
  {/each}
</div>
