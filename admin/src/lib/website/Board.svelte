<script lang="ts">
  import Icon from '../components/Icon.svelte';
  import { onMount } from 'svelte';
  import Page from './Page.svelte';
  import type { Site, WebPage } from './site';
  let {
    site,
    current,
    pick,
    open,
    settings,
    connect,
    arrange,
    move
  }: {
    site: Site;
    current: number;
    pick: (i: number) => void;
    open: (i: number) => void;
    settings: (i: number) => void;
    connect: (i: number, j?: number, to?: string) => void;
    arrange: () => void;
    move: (i: number, x: number, y: number) => void;
  } = $props();
  let host: HTMLDivElement;
  let zoom = $state(1),
    left = $state(0),
    top = $state(0);
  let drag = $state<{
    i: number;
    type: 'wire' | 'pan' | 'card';
    x: number;
    y: number;
    dx: number;
    dy: number;
    pointer: number;
  } | null>(null);
  function fit() {
    const pages = site.pages,
      x = Math.min(...pages.map((p) => p.x)),
      y = Math.min(...pages.map((p) => p.y));
    const width = Math.max(...pages.map((p) => p.x)) + 258 - x,
      height = Math.max(...pages.map((p) => p.y)) + 224 - y;
    if (host.clientWidth < 740) {
      zoom = 0.85;
      left = (host.clientWidth - 258 * zoom) / 2 - pages[current].x * zoom;
      top = 80 - pages[current].y * zoom;
      return;
    }
    zoom = Math.min(1.18, (host.clientWidth - 90) / width, Math.max(180, host.clientHeight - 140) / height);
    left = (host.clientWidth - width * zoom) / 2 - x * zoom;
    top = 42 + (host.clientHeight - 118 - height * zoom) / 2 - y * zoom;
  }
  onMount(() => {
    const observer = new ResizeObserver(fit);
    observer.observe(host);
    return () => observer.disconnect();
  });
  const count = $derived(site.pages.length);
  $effect(() => {
    void count;
    if (host) requestAnimationFrame(fit);
  });
  function scale(n: number) {
    const factor = Math.min(2, Math.max(0.08, zoom * n)) / zoom;
    left = host.clientWidth / 2 + (left - host.clientWidth / 2) * factor;
    top = host.clientHeight / 2 + (top - host.clientHeight / 2) * factor;
    zoom *= factor;
  }
  function start(e: PointerEvent, i: number, type: 'wire' | 'pan' | 'card') {
    if (e.button !== 0) return;
    e.stopPropagation();
    if (i >= 0) pick(i);
    drag = { i, type, x: e.clientX, y: e.clientY, dx: 0, dy: 0, pointer: e.pointerId };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }
  function finish(e: PointerEvent) {
    if (!drag || drag.pointer !== e.pointerId) return;
    const { dx, dy, i, type } = drag;
    drag = null;
    if (type === 'pan') {
      left += dx;
      top += dy;
      return;
    }
    const p = site.pages[i];
    if (!p) return;
    if (type === 'wire') {
      const to = document.elementFromPoint(e.clientX, e.clientY)?.closest<HTMLElement>('[data-node]')
        ?.dataset.node;
      connect(i, -1, to === p.id ? undefined : to);
    } else if (Math.abs(dx) + Math.abs(dy) > 4)
      move(i, Math.round(p.x + dx / zoom), Math.round(p.y + dy / zoom));
  }
  const pages = $derived(
    site.pages.map((p, i) =>
      drag?.type === 'card' && drag.i === i ? { ...p, x: p.x + drag.dx / zoom, y: p.y + drag.dy / zoom } : p
    )
  );
  function edge(p: WebPage, q: WebPage, index: number) {
    const rank = p.links.slice(0, index).filter((l) => l.to === q.id).length;
    const vertical = Math.abs(q.x - p.x) < 258;
    const sign = Math.sign(vertical ? q.y - p.y : q.x - p.x) || 1;
    const lane = sign * ((q.links.some((l) => l.to === p.id) ? 24 : 0) + rank * 44);
    const x = p.x + 129 + (vertical ? 0 : 129 * sign);
    const y = p.y + 111 + (vertical ? 111 * sign : 0);
    const u = q.x + 129 - (vertical ? 0 : 136 * sign);
    const v = q.y + 111 - (vertical ? 118 * sign : 0);
    const dx = vertical ? (lane * 4) / 3 : (u - x) / 2;
    const dy = vertical ? (v - y) / 2 : (lane * 4) / 3;
    const path = `M${x} ${y} C${x + dx} ${y + dy} ${vertical ? u + dx : u - dx} ${vertical ? v - dy : v + dy} ${u} ${v}`;
    return { path, x: (x + u) / 2 + (vertical ? lane : 0), y: (y + v) / 2 + (vertical ? 0 : lane) };
  }
  const wires = $derived(
    pages.flatMap((p, i) =>
      p.links.flatMap((l, j) => {
        const q = pages.find((t) => t.id === l.to);
        return q
          ? [{ ...edge(p, q, j), i, j, label: l.label, title: `Edit ${p.name} → ${q.name}: ${l.label}` }]
          : [];
      })
    )
  );
</script>

<svelte:window
  onpointermove={(e) => {
    if (drag && e.pointerId === drag.pointer) {
      drag.dx = e.clientX - drag.x;
      drag.dy = e.clientY - drag.y;
    }
  }}
  onpointerup={finish}
  onpointercancel={() => (drag = null)}
/>
<div class="board" bind:this={host}>
  <button class="pan" aria-label="Pan map" onpointerdown={(e) => start(e, -1, 'pan')}></button>
  <div
    class="world"
    style:transform={'translate(' +
      (left + (drag?.type === 'pan' ? drag.dx : 0)) +
      'px,' +
      (top + (drag?.type === 'pan' ? drag.dy : 0)) +
      'px) scale(' +
      zoom +
      ')'}
  >
    <svg width="1" height="1" aria-hidden="true">
      <defs>
        <marker id="arrow" markerWidth="8" markerHeight="8" refX="7" refY="4" orient="auto">
          <path d="M0 0L8 4L0 8" fill="var(--link)" />
        </marker>
      </defs>
      {#each wires as w, k (k)}
        <path class="strand" class:lit={w.i === current} d={w.path} marker-end="url(#arrow)" />
        <path class="hit" d={w.path} role="presentation" onclick={() => connect(w.i, w.j)} />
      {/each}
      {#if drag?.type === 'wire' && pages[drag.i]}<path
          d={'M' +
            (pages[drag.i].x + 258) +
            ' ' +
            (pages[drag.i].y + 110) +
            ' l' +
            drag.dx / zoom +
            ' ' +
            drag.dy / zoom}
          stroke="currentColor"
          stroke-dasharray="5"
        />{/if}
    </svg>
    {#each wires as w, k (k)}
      <button
        class="edge"
        title={w.title}
        aria-label={w.title}
        style:left={w.x + 'px'}
        style:top={w.y + 'px'}
        onclick={() => connect(w.i, w.j)}
      >
        <Icon name="edit" size={12} />
        <span>{w.label}</span>
      </button>
    {/each}
    {#each pages as p, i (p.id)}
      <div
        data-node={p.id}
        class="node"
        class:active={current === i}
        style:left={p.x + 'px'}
        style:top={p.y + 'px'}
      >
        <div class="row">
          <button
            class="grip"
            aria-label={'Select ' + p.name}
            onpointerdown={(e) => start(e, i, 'card')}
            onclick={() => pick(i)}
          >
            <Icon name={i ? 'articles' : 'home'} size={18} /><strong>{p.name}<small>{p.path}</small></strong>
          </button>
          <button aria-label={'Settings for ' + p.name} onclick={() => settings(i)}><Icon name="more" size={18} /></button>
        </div>
        <div class="thumb">
          <!-- shortcut: each card renders live widgets (fetches and timers); use static previews if large boards get slow -->
          <div inert class="miniature"><Page page={site.pages[i]} index={i} theme={site.theme} /></div>
          <button aria-label={'Open ' + p.name} onclick={() => open(i)}></button>
        </div>
        <div class="row">
          <button onclick={() => connect(i)}><Icon name="link" size={16} />{p.links.length} links</button><button
            class="accent"
            onclick={() => open(i)}
          >
            Edit page<Icon name="chevron-right" size={16} />
          </button>
        </div>
        <button
          class="port"
          aria-label={'Connect from ' + p.name}
          onpointerdown={(e) => start(e, i, 'wire')}
          onclick={(e) => {
            if (!e.detail) connect(i);
          }}
        >
          +
        </button>
      </div>
    {/each}
  </div>
  <details class="connections">
    <summary>{pages[current].name} · {pages[current].links.length} links</summary>
    {#each pages[current].links as l, j (j)}
      <button onclick={() => connect(current, j)}>
        {l.label} → {pages.find((q) => q.id === l.to)?.name}
      </button>
    {/each}
    <button class="accent" onclick={() => connect(current)}><Icon name="add" size={16} />Add connection</button>
  </details>
  <div class="hint">{pages.length} pages · Drag background to pan</div>
  <div class="zoom">
    <button aria-label="Zoom out" onclick={() => scale(0.8)}>−</button><button onclick={fit}>
      Fit · {Math.round(zoom * 100)}%
    </button><button aria-label="Zoom in" onclick={() => scale(1.25)}>+</button><button
      onclick={() => {
        arrange();
        requestAnimationFrame(fit);
      }}
    >
      Arrange
    </button>
  </div>
</div>

<style>
  .board,
  .pan {
    position: absolute;
    inset: 0;
    overflow: hidden;
  }
  .pan {
    width: 100%;
    height: 100%;
    cursor: grab;
    touch-action: none;
    background: transparent;
    border: 0;
  }
  .world {
    position: absolute;
    transform-origin: 0 0;
  }
  .node,
  svg,
  .edge {
    position: absolute;
  }
  svg {
    overflow: visible;
    pointer-events: none;
  }
  .node,
  .zoom {
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: 15px;
    box-shadow: var(--shadow);
  }
  .node {
    width: 258px;
    height: 222px;
    padding: 8px;
  }
  .active {
    outline: 2px solid var(--focus);
    outline-offset: 3px;
  }
  .row,
  .zoom {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  button {
    font-size: 13px;
    padding: 6px 8px;
    background: var(--surface);
  }
  .node button,
  .zoom button {
    border: 0;
  }
  .node .grip {
    display: flex;
    text-align: left;
    gap: 10px;
    align-items: center;
    justify-content: start;
    width: 195px;
    cursor: grab;
    touch-action: none;
  }
  .grip strong,
  small {
    display: block;
    max-width: 145px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  small {
    font-weight: 400;
    color: var(--text-muted);
    font-size: 11px;
  }
  .board {
    background: radial-gradient(var(--border) 1px, transparent 1px) 0 0/20px 20px;
  }
  .thumb {
    position: relative;
    height: 120px;
    overflow: hidden;
    margin: 3px 0 6px;
    border-radius: 8px;
    background: white;
  }
  .miniature {
    width: 1000px;
    transform: scale(0.24);
    transform-origin: 0 0;
    pointer-events: none;
  }
  .thumb button {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    background: transparent;
    border: none;
  }
  .thumb button:focus-visible {
    outline: 2px solid var(--focus);
    outline-offset: -3px;
  }
  .strand,
  .hit {
    fill: none;
    stroke: var(--link);
    stroke-width: 2;
    opacity: 0.45;
  }
  .lit {
    opacity: 1;
  }
  .hit {
    pointer-events: stroke;
    stroke: transparent;
    stroke-width: 20;
    vector-effect: non-scaling-stroke;
    cursor: pointer;
  }
  .hit:hover {
    stroke: var(--link);
    opacity: 0.15;
  }
  .world .edge {
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: 20px;
    min-height: 32px;
    max-width: 100px;
    z-index: 1;
  }
  .world .edge:is(:hover, :focus-visible) {
    outline: 2px solid var(--focus);
  }
  .connections {
    position: absolute;
    left: 16px;
    bottom: 19px;
    background: var(--surface);
    border: 1px solid var(--border);
    padding: 12px;
    border-radius: 16px;
    max-width: min(260px, 85%);
    max-height: 45%;
    overflow: auto;
  }
  .connections summary {
    cursor: pointer;
    font-size: 14px;
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .connections button {
    display: block;
    width: 100%;
    text-align: left;
    white-space: normal;
    overflow-wrap: anywhere;
    margin-top: 6px;
  }
  .node .port {
    position: absolute;
    top: 100px;
    right: -11px;
    background: var(--accent);
    color: var(--accent-on);
    padding: 0;
    width: 24px;
    min-height: 24px;
    height: 24px;
    border-radius: 50%;
    cursor: crosshair;
    touch-action: none;
  }
  .accent,
  .edge {
    color: var(--link);
  }
  .edge {
    transform: translate(-50%, -50%);
    display: flex;
    align-items: center;
    gap: 4px;
    max-width: 138px;
    min-height: 28px;
    white-space: nowrap;
    font-size: 11px;
    padding: 4px 8px;
  }
  .edge span {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .zoom {
    position: absolute;
    right: 16px;
    bottom: 19px;
    padding: 5px;
  }
  @media (max-width: 950px) {
    .zoom,
    .connections {
      bottom: 144px;
    }
  }
  .hint {
    position: absolute;
    top: 18px;
    left: 21px;
    font-size: 13px;
    color: var(--text-muted);
    pointer-events: none;
  }
  .zoom {
    bottom: 16px;
    left: 50%;
    right: auto;
    transform: translateX(-50%);
    white-space: nowrap;
    box-shadow: var(--shadow);
  }
  .node {
    box-shadow: var(--shadow);
    border-radius: 18px;
  }
  .active {
    outline-offset: -1px;
  }
  .active .grip {
    color: var(--link);
  }
  @media (min-width: 951px) {
    .board {
      inset: 56px 282px 0 0;
    }
    .connections {
      display: none;
    }
  }
  @media (max-width: 950px) {
    .board {
      top: 54px;
    }
    .hint {
      display: none;
    }
    .connections {
      bottom: 66px;
    }
    .zoom {
      bottom: 8px;
    }
  }
  .board .node {
    border-radius: 17px;
    box-shadow: var(--shadow);
  }
  .board .zoom {
    border-radius: 36px;
    background: var(--surface);
    border: 1px solid var(--border-soft);
  }
  .board .port {
    background: var(--accent);
    color: var(--accent-on);
  }
</style>
