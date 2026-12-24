<script lang="ts">
  import Icon from '../components/Icon.svelte';
  import { onMount } from 'svelte';
  import Page from './Page.svelte';
  import type { Site, WebPage } from './site';
  let {
    site,
    current,
    show = (p) => p,
    notes = {},
    pick,
    open,
    settings,
    connect,
    arrange,
    move
  }: {
    site: Site;
    current: number;
    /** A page with the parts that come from entries. */
    show?: (p: WebPage) => WebPage;
    /** What content pages and their lists are, by the ID of the page. */
    notes?: Record<string, string>;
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
    return { path, x: (x + u) / 2 + (vertical ? lane : 0), y: (y + v) / 2 + lane };
  }
  const wires = $derived(
    pages.flatMap((p, i) =>
      // Content pages and their lists have the menu of the whole website, so their links show once chosen.
      (notes[p.id] && i !== current ? [] : p.links).flatMap((l, j) => {
        const q = pages.find((t) => t.id === l.to);
        return q
          ? [{ ...edge(p, q, j), i, j, label: l.label, title: `Edit ${p.name} → ${q.name}: ${l.label}` }]
          : [];
      })
    )
  );

  /** A list leads to its entries without a link of its own. */
  const lists = $derived(
    pages.flatMap((p) => {
      const list = pages.find((q) => q.id === p.entries?.list);
      return list && !list.links.some((l) => l.to === p.id) ? [edge(list, p, 0).path] : [];
    })
  );

  const buttonClass = 'border-0 bg-panel px-2 py-1.5 text-sm hover:not-disabled:bg-line-soft';
  /** The card is 222 high and the lines are drawn to that size, so its last row stays low. */
  const footClass = 'min-h-7 border-0 bg-panel px-2 py-0.5 text-sm hover:not-disabled:bg-line-soft';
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
<div class="board absolute inset-0 overflow-hidden [background:radial-gradient(var(--color-line)_1px,transparent_1px)_0_0/20px_20px] max-[950px]:top-13.5 min-[950px]:top-14 min-[950px]:right-70.5 min-[950px]:bottom-0 min-[950px]:left-0" bind:this={host}>
  <button class="absolute inset-0 size-full cursor-grab touch-none overflow-hidden border-0 bg-transparent px-2 py-1.5 text-sm hover:not-disabled:bg-line-soft" aria-label="Pan map" onpointerdown={(e) => start(e, -1, 'pan')}></button>
  <div
    class="absolute [transform-origin:0_0]"
    style:transform={'translate(' +
      (left + (drag?.type === 'pan' ? drag.dx : 0)) +
      'px,' +
      (top + (drag?.type === 'pan' ? drag.dy : 0)) +
      'px) scale(' +
      zoom +
      ')'}
  >
    <svg class="pointer-events-none absolute overflow-visible" width="1" height="1" aria-hidden="true">
      <defs>
        <marker id="arrow" markerWidth="8" markerHeight="8" refX="7" refY="4" orient="auto">
          <path d="M0 0L8 4L0 8" fill="var(--color-link)" />
        </marker>
      </defs>
      {#each lists as d (d)}<path class="fill-none stroke-link stroke-2 opacity-45" stroke-dasharray="6 6" {d} marker-end="url(#arrow)" />{/each}
      {#each wires as w, k (k)}
        <path class="fill-none stroke-link stroke-2 opacity-45 [&.lit]:opacity-100" class:lit={w.i === current} d={w.path} marker-end="url(#arrow)" />
        <path class="hit [pointer-events:stroke] cursor-pointer fill-none stroke-transparent stroke-20 opacity-45 [vector-effect:non-scaling-stroke] hover:stroke-link hover:opacity-15" d={w.path} role="presentation" onclick={() => connect(w.i, w.j)} />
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
        class="absolute z-1 flex min-h-8 max-w-25 -translate-x-1/2 -translate-y-1/2 items-center gap-1 rounded-xl border border-line bg-panel px-2 py-1 text-[11px] whitespace-nowrap text-link active:not-disabled:scale-[0.98] motion-reduce:active:not-disabled:transform-none [&:is(:hover,:focus-visible)]:outline-2 [&:is(:hover,:focus-visible)]:outline-link"
        title={w.title}
        aria-label={w.title}
        style:left={w.x + 'px'}
        style:top={w.y + 'px'}
        onclick={() => connect(w.i, w.j)}
      >
        <Icon name="edit" size={12} />
        <span class="overflow-hidden text-ellipsis">{w.label}</span>
      </button>
    {/each}
    {#each pages as p, i (p.id)}
      <div
        data-node={p.id}
        class="node absolute h-55.5 w-64.5 rounded-[17px] border border-line bg-panel p-2 shadow-card [&.active]:outline-2 [&.active]:-outline-offset-1 [&.active]:outline-link [&.many]:shadow-[5px_5px_0_-1px_var(--color-panel),5px_5px_0_0_var(--color-line),10px_10px_0_-1px_var(--color-panel),10px_10px_0_0_var(--color-line)]"
        class:active={current === i}
        class:many={!!p.entries}
        style:left={p.x + 'px'}
        style:top={p.y + 'px'}
      >
        <div class="flex items-center justify-between">
          <button
            class="grip flex w-48.75 cursor-grab touch-none items-center justify-start gap-2.5 border-0 bg-panel px-2 py-1.5 text-left text-sm hover:not-disabled:bg-line-soft [.active_&]:text-link"
            aria-label={'Select ' + p.name}
            onpointerdown={(e) => start(e, i, 'card')}
            onclick={() => pick(i)}
          >
            <Icon name={i ? 'articles' : 'home'} size={18} /><strong class="block max-w-36.25 truncate">{p.name}<small class="block max-w-36.25 truncate text-[11px] font-normal text-muted">{p.path}</small></strong>
          </button>
          <button class={buttonClass} aria-label={'Settings for ' + p.name} onclick={() => settings(i)}><Icon name="more" size={18} /></button>
        </div>
        <div class="relative mt-0.75 mb-1.5 h-30 overflow-hidden rounded-sm bg-white">
          <!-- shortcut: each card renders live widgets (fetches and timers); use static previews if large boards get slow -->
          <div inert class="pointer-events-none w-250 [transform-origin:0_0] scale-[0.24]"><Page page={show(site.pages[i])} index={i} theme={site.theme} /></div>
          <button class="absolute inset-0 size-full border-0 bg-transparent px-2 py-1.5 text-sm focus-visible:outline-2 focus-visible:-outline-offset-3 focus-visible:outline-link" aria-label={'Open ' + p.name} onclick={() => open(i)}></button>
        </div>
        <div class="flex items-center justify-between">
          {#if notes[p.id]}<span class="min-w-0 truncate px-2 text-sm text-muted">{notes[p.id]}</span>
          {:else}<button class={footClass} onclick={() => connect(i)}><Icon name="link" size={16} />{p.links.length} {p.links.length === 1 ? 'link' : 'links'}</button>{/if}<button
            class={[footClass, 'text-link']}
            onclick={() => open(i)}
          >
            {p.entries ? 'Edit' : 'Edit page'}<Icon name="chevron-right" size={16} />
          </button>
        </div>
        <button
          class="absolute top-25 -right-2.75 size-6 min-h-6 cursor-crosshair touch-none rounded-full border-0 bg-accent p-0 text-sm text-on-accent"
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
  <details class="absolute bottom-4.75 left-4 max-h-[45%] max-w-[min(260px,85%)] overflow-auto rounded-[16px] border border-line bg-panel p-3 max-[950px]:bottom-16.5 min-[950px]:hidden">
    <summary class="cursor-pointer text-control font-semibold wrap-anywhere">{pages[current].name} · {pages[current].links.length} links</summary>
    {#each pages[current].links as l, j (j)}
      <button class="mt-1.5 block w-full bg-panel px-2 py-1.5 text-left text-sm wrap-anywhere whitespace-normal hover:not-disabled:bg-line-soft" onclick={() => connect(current, j)}>
        {l.label} → {pages.find((q) => q.id === l.to)?.name}
      </button>
    {/each}
    <button class="mt-1.5 block w-full bg-panel px-2 py-1.5 text-left text-sm wrap-anywhere whitespace-normal text-link hover:not-disabled:bg-line-soft" onclick={() => connect(current)}><Icon name="add" size={16} />Add connection</button>
  </details>
  <div class="pointer-events-none absolute top-4.5 left-5.25 text-sm text-muted max-[950px]:hidden">{pages.length} pages · Drag background to pan</div>
  <div class="absolute right-auto bottom-4 left-1/2 flex -translate-x-1/2 items-center justify-between rounded-[36px] border border-line-soft bg-panel p-1.25 whitespace-nowrap shadow-card max-[950px]:bottom-2">
    <button class={buttonClass} aria-label="Zoom out" onclick={() => scale(0.8)}>−</button><button class={buttonClass} onclick={fit}>
      Fit · {Math.round(zoom * 100)}%
    </button><button class={buttonClass} aria-label="Zoom in" onclick={() => scale(1.25)}>+</button><button class={buttonClass}
      onclick={() => {
        arrange();
        requestAnimationFrame(fit);
      }}
    >
      Arrange
    </button>
  </div>
</div>
