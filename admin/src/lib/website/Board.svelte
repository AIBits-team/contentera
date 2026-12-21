<script lang="ts">
  import { onMount } from 'svelte';
  import { art } from './art';
  import type { Site, WebPage } from './site';
  let {
    site,
    current,
    pick,
    open,
    settings,
    connect,
    move
  }: {
    site: Site;
    current: number;
    pick: (i: number) => void;
    open: (i: number) => void;
    settings: (i: number) => void;
    connect: (i: number, j?: number, to?: string) => void;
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
    zoom = Math.min(1.18, (host.clientWidth - 90) / width, Math.max(180, host.clientHeight - 215) / height);
    left = (host.clientWidth - width * zoom) / 2 - x * zoom;
    top = 64 + (host.clientHeight - 200 - height * zoom) / 2 - y * zoom;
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
    } else if (Math.abs(dx) + Math.abs(dy) > 4) move(i, Math.round(p.x + dx / zoom), Math.round(p.y + dy / zoom));
  }
  const pages = $derived(
    site.pages.map((p, i) =>
      drag?.type === 'card' && drag.i === i ? { ...p, x: p.x + drag.dx / zoom, y: p.y + drag.dy / zoom } : p
    )
  );
  function edge(p: WebPage, q: WebPage) {
    const a = p.x + 258,
      b = p.y + 110,
      c = q.x - 7,
      d = q.y + 110;
    if (c > a + 10)
      return { path: `M${a} ${b} C${a + 90} ${b} ${c - 90} ${d} ${c} ${d}`, x: (a + c) / 2, y: (b + d) / 2 };
    if (Math.abs(q.x - p.x) < 140 && q.y > p.y + 228)
      return {
        path: `M${p.x + 129} ${p.y + 222} L${q.x + 129} ${q.y - 7}`,
        x: p.x + 129,
        y: (p.y + 222 + q.y) / 2
      };
    const y = Math.max(p.y, q.y) + 254;
    return { path: `M${a} ${b} h32 V${y} H${c - 22} V${d} H${c}`, x: (a + c) / 2, y };
  }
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
          <path d="M0 0L8 4L0 8" fill="#8873df" />
        </marker>
      </defs>
      {#each pages as p, k (k)}
        {#each p.links as l, k (k)}
          <path
            d={edge(
              p,
              pages.find((t) => t.id === l.to)!
            ).path}
            fill="none"
            stroke="#8873df"
            stroke-width="2"
            marker-end="url(#arrow)"
          />
        {/each}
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
    {#each pages as p, i (p.id)}
      {#each p.links as l, j (j)}
        {@const pos = edge(
          p,
          pages.find((t) => t.id === l.to)!
        )}
        <button class="edge" style:left={pos.x + 'px'} style:top={pos.y + 'px'} onclick={() => connect(i, j)}>
          {l.label}
        </button>
      {/each}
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
            <span>{i ? '▤' : '⌂'}</span><strong>{p.name}<small>{p.path}</small></strong>
          </button>
          <button aria-label={'Settings for ' + p.name} onclick={() => settings(i)}>•••</button>
        </div>
        <button class="thumb" aria-label={'Open ' + p.name} onclick={() => open(i)}>
          <span>{p.blocks.find(b=>b.kind!=='Header')?.heading??p.name}</span><img src={art[i % 4]} alt="" />
        </button>
        <div class="row">
          <button onclick={() => connect(i)}>↗ {p.links.length} links</button><button
            class="accent"
            onclick={() => open(i)}
          >
            Edit page ↗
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
  <div class="zoom">
    <button aria-label="Zoom out" onclick={() => scale(0.8)}>−</button><button onclick={fit}>
      Fit · {Math.round(zoom * 100)}%
    </button><button aria-label="Zoom in" onclick={() => scale(1.25)}>+</button>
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
    box-shadow: 0 5px 20px #23253b0c;
  }
  .node {
    width: 258px;
    height: 222px;
    padding: 8px;
  }
  .active {
    outline: 2px solid var(--accent);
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
  .grip span {
    color: var(--accent);
    font-size: 20px;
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
  .node .thumb {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    height: 120px;
    padding: 0;
    overflow: hidden;
    margin: 3px 0 6px;
    background: #faf0dc;
    color: #183a30;
    white-space: normal;
  }
  .thumb span {
    padding: 12px;
    font: 20px Georgia;
    text-align: left;
    overflow-wrap: anywhere;
    max-height: 114px;
  }
  .thumb img {
    width: 49%;
    height: 100%;
    object-fit: cover;
  }
  .node .port {
    position: absolute;
    top: 100px;
    right: -11px;
    background: #5c48db;
    color: #fff;
    padding: 0;
    width: 22px;
    height: 22px;
    border-radius: 50%;
    cursor: crosshair;
    touch-action: none;
  }
  .accent,
  .edge {
    color: var(--accent);
  }
  .edge {
    transform: translate(-50%, -50%);
    max-width: 138px;
    overflow: hidden;
    text-overflow: ellipsis;
    display: block;
    white-space: nowrap;
    font-size: 11px;
    padding: 4px 8px;
  }
  .zoom {
    position: absolute;
    right: 16px;
    bottom: 19px;
    padding: 5px;
  }
  @media (max-width: 950px) {
    .zoom {
      bottom: 144px;
    }
  }
</style>
