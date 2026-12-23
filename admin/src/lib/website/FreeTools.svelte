<script lang="ts" module>
  import type { Rect } from './free';
  import type { Block, Kind } from './site';
  /** What the editor saves after a change: the places in pixels on a row of `width`. */
  export type Arrangement = {
    list: Rect[];
    width: number;
    /** The element that changed, or -1 for the row. */
    id: number;
    /** Changes with the same tag shortly after each other are one step to undo. */
    tag?: string;
    /** Stands last in `list`. */
    added?: Kind | Block | number;
    min?: number;
  };
</script>

<script lang="ts">
  import { bottom, fresh, shape, unit, type Edge, type Free, type Guide } from './free';
  import { measure, type Session } from './arrange';
  import { section } from './site';
  let {
    row,
    free,
    blocks,
    first,
    gap,
    chosen,
    snap,
    columns,
    dragged,
    items,
    save,
    pick,
    widgets
  }: {
    row: number;
    free: Free;
    blocks: Block[];
    /** The position of the row's first element on the page. */
    first: number;
    gap: number;
    /** The row is the one being edited. */
    chosen: boolean;
    snap: boolean;
    columns: boolean;
    /** What comes from the library or the layers: a kind, a saved widget, or an element of this page. */
    dragged: number | Kind | Block | number[] | null;
    /** Elements of the page, to know what a number stands for. */
    items: Block[];
    save: (a: Arrangement) => void;
    pick: () => void;
    widgets: () => void;
  } = $props();
  type Gesture = {
    session: Session;
    id: number;
    kind: 'move' | Edge | 'row';
    /** The pointer when it went down, and where the row was. */
    x: number;
    y: number;
    result: Rect[];
    min?: number;
    added?: Arrangement['added'];
    /** The row does not get lower while someone drags, so there is room to drop. */
    floor: number;
  };
  let gesture: Gesture | undefined;
  let look = $state.raw<{ slot?: Rect; guides: Guide[]; note?: string; at?: Rect; moving: boolean } | null>(null);
  let layer: HTMLElement;
  const root = () => layer.parentElement!;
  const now = (extra?: { rect: Rect; block: Block }) =>
    measure(root(), { saved: free.Desktop, blocks, gap, snap, extra });

  function follow(e: { clientX: number; clientY: number; altKey?: boolean }) {
    const g = gesture;
    if (!g) return;
    const { session: s, id } = g;
    // The page may have scrolled since the pointer went down.
    const frame = root().getBoundingClientRect();
    const dx = (e.clientX - frame.left) / s.scale - g.x,
      dy = (e.clientY - frame.top) / s.scale - g.y;
    if (g.kind === 'row') {
      g.min = Math.max(0, g.min! + dy);
      g.y += dy;
      s.show(s.list, -1, g.min);
      look = { guides: [], moving: false };
      return;
    }
    const moving = g.kind === 'move';
    const work = e.altKey ? s.free : s;
    const step = moving
      ? work.drag(s.list, id, dx, dy)
      : work.resize(s.list, id, g.kind as Edge, dx, dy);
    g.result = step.list;
    s.show(step.list.with(id, step.raw), id, Math.max(g.floor, bottom(step.list)));
    const land = step.list[id];
    const far = Math.abs(land.x - step.raw.x) + Math.abs(land.y - step.raw.y) > 3;
    look = {
      guides: step.guides,
      moving,
      slot: g.added !== undefined || far ? land : undefined,
      at: moving ? undefined : step.raw,
      note: moving
        ? undefined
        : Math.round((step.raw.w / s.width) * 100) + '% wide' + (g.kind.length > 1 || 'ns'.includes(g.kind) ? ', ' + Math.round(step.raw.h) + ' px high' : '')
    };
  }
  function finish(keep: boolean) {
    const g = gesture;
    gesture = undefined;
    look = null;
    if (!g) return;
    if (keep)
      save({
        list: g.result,
        width: g.session.width,
        id: g.id,
        ...(g.added === undefined ? {} : { added: g.added }),
        ...(g.kind === 'row' ? { min: g.min } : {})
      });
    g.session.end();
    // The toolbar was hidden and finds its place again.
    requestAnimationFrame(() => window.dispatchEvent(new Event('resize')));
  }

  function press(e: PointerEvent) {
    const target = e.target as HTMLElement;
    if (e.button || !e.isPrimary || gesture || target.closest('.floating, input, select, textarea')) return;
    const edge = target.closest<HTMLElement>('[data-edge]')?.dataset.edge as Gesture['kind'] | undefined;
    const node = target.closest<HTMLElement>('.el');
    if (!node && !edge) {
      if (target === root() || target === layer) pick();
      return;
    }
    // Someone who is writing selects words.
    if (!edge && target.closest('[contenteditable]') === document.activeElement && document.activeElement) return;
    if (edge) e.preventDefault();
    const id = edge === 'row' ? -1 : +node!.dataset.el!;
    const down = { clientX: e.clientX, clientY: e.clientY };
    let frame = 0;
    let last: PointerEvent | undefined;
    const move = (ev: PointerEvent) => {
      if (ev.pointerId !== e.pointerId) return;
      if (!gesture) {
        if (Math.hypot(ev.clientX - down.clientX, ev.clientY - down.clientY) < 4) return;
        (document.activeElement as HTMLElement | null)?.blur();
        getSelection()?.removeAllRanges();
        const session = now();
        const box = root().getBoundingClientRect();
        gesture = {
          session,
          id,
          kind: edge ?? 'move',
          x: (down.clientX - box.left) / session.scale,
          y: (down.clientY - box.top) / session.scale,
          result: session.list,
          floor: box.height / session.scale,
          min: edge === 'row' ? box.height / session.scale : undefined
        };
      }
      last = ev;
      frame ||= requestAnimationFrame(() => {
        frame = 0;
        if (last) follow(last);
      });
    };
    const up = (ev: Event) => {
      if (ev instanceof PointerEvent && ev.pointerId !== e.pointerId) return;
      if (ev instanceof KeyboardEvent && ev.key !== 'Escape') return;
      stop.abort();
      cancelAnimationFrame(frame);
      if (!gesture) return;
      const keep = ev.type === 'pointerup';
      if (keep) follow(ev as PointerEvent);
      finish(keep);
      // The click that ends a drag is not a click on the button underneath.
      const quiet = (c: Event) => (c.preventDefault(), c.stopPropagation());
      window.addEventListener('click', quiet, { capture: true, once: true });
      setTimeout(() => window.removeEventListener('click', quiet, true));
    };
    const stop = new AbortController();
    const signal = stop.signal;
    window.addEventListener('pointermove', move, { signal });
    window.addEventListener('pointerup', up, { signal });
    window.addEventListener('pointercancel', up, { signal });
    window.addEventListener('keydown', up, { signal });
  }

  function arrows(e: KeyboardEvent) {
    const by = { ArrowLeft: [-8, 0], ArrowRight: [8, 0], ArrowUp: [0, -8], ArrowDown: [0, 8] }[e.key];
    const target = e.target as HTMLElement;
    const edge = target.closest('[data-edge="row"]');
    if (!by || gesture || !(edge || target.closest('.selector'))) return;
    e.preventDefault();
    const s = now();
    if (edge) {
      const min = Math.max(0, root().offsetHeight + by[1]);
      s.end();
      if (by[1]) save({ list: s.list, width: s.width, id: -1, min, tag: 'row' });
      return;
    }
    const id = +target.closest<HTMLElement>('.el')!.dataset.el!;
    const kind = shape(blocks[id].kind);
    const step = e.shiftKey
      ? by[1] && kind !== 'fill'
        ? undefined
        : s.free.resize(s.list, id, by[0] ? 'e' : 's', by[0], by[1])
      : s.free.nudge(s.list, id, by[0], by[1]);
    s.end();
    if (step) save({ list: step.list, width: s.width, id, tag: 'key' + first + ':' + id });
  }

  function over(e: DragEvent) {
    if (dragged === null || Array.isArray(dragged)) return;
    e.preventDefault();
    e.stopPropagation();
    if (!gesture) {
      const inside = typeof dragged === 'number' && dragged >= first && dragged < first + blocks.length;
      const block =
        typeof dragged === 'number' ? items[dragged] : typeof dragged === 'string' ? section(dragged) : dragged;
      const { offsetWidth: width, offsetHeight: height } = root();
      const f = width / unit;
      const r = fresh(block.kind);
      const rect: Rect = { ...r, w: r.w * f, h: r.h * f };
      const session = now(inside ? undefined : { rect, block });
      const id = inside ? dragged as number - first : session.list.length - 1;
      const held = session.list[id];
      gesture = {
        session,
        id,
        kind: 'move',
        // The pointer holds the element by its middle.
        x: held.x + held.w / 2,
        y: held.y + Math.min(held.h / 2, 60),
        result: session.list,
        floor: height + 80,
        added: inside ? undefined : dragged
      };
    }
    follow(e);
  }
  function leave(e: DragEvent) {
    // Moving from one element of the row to another is not leaving it.
    const r = root().getBoundingClientRect();
    const inside = e.clientX > r.left && e.clientX < r.right && e.clientY > r.top && e.clientY < r.bottom;
    if (gesture && !inside) finish(false);
  }
  function drop(e: DragEvent) {
    over(e);
    if (gesture) finish(true);
  }
  function listen(node: HTMLElement) {
    const row = node.parentElement!;
    const stop = new AbortController();
    const early = { capture: true, signal: stop.signal };
    row.addEventListener('pointerdown', press, { signal: stop.signal });
    row.addEventListener('keydown', arrows, { signal: stop.signal });
    // Elements of this row move with the pointer, not with the browser's own dragging.
    row.addEventListener('dragstart', (e) => (e.preventDefault(), e.stopPropagation()), early);
    row.addEventListener('dragover', over, early);
    row.addEventListener('dragleave', leave, early);
    row.addEventListener('drop', drop, early);
    return {
      destroy() {
        stop.abort();
        gesture?.session.end();
      }
    };
  }
  // A drag that ends somewhere else leaves the row as it was.
  $effect(() => {
    if (dragged === null && gesture?.added !== undefined) finish(false);
  });
  const px = (n: number) => n + 'px';
</script>

{#snippet box(look: string, r: Guide)}
  <div class={['absolute box-border', look]} style:left={px(r.x)} style:top={px(r.y)} style:width={px(r.w)} style:height={px(r.h)}></div>
{/snippet}
<div
  class={[
    'layer pointer-events-none z-10 font-sans text-control leading-[1.4] tracking-normal',
    blocks.length ? 'absolute inset-0' : 'relative col-span-full min-h-50'
  ]}
  data-row={row}
  bind:this={layer}
  use:listen
>
  <div class={['absolute -inset-1.5 border border-dashed border-accent [.free:hover>.layer>&]:opacity-100', (!chosen || !blocks.length) && 'opacity-0']}></div>
  {#if columns || look?.moving}<div class="absolute inset-0 grid grid-cols-12 gap-3">
      {#each { length: 12 }, i (i)}<i class="bg-accent/8"></i>{/each}
    </div>{/if}
  <!-- It only fades while something is held above it: a drop on an element that has gone is lost. -->
  {#if !blocks.length}<button
      class={['pointer-events-auto absolute inset-0 grid w-full cursor-pointer place-content-center justify-items-center gap-1.5 rounded-lg border-[1.5px] border-dashed border-accent bg-panel text-control font-normal text-fg', look && 'opacity-0']}
      onclick={widgets}
    >
      <strong class="text-body">Drag a widget here</strong>
      <span class="text-muted">Drop it anywhere in the row. The row grows to fit.</span>
    </button>{/if}
  <!-- Something dropped just below the row still lands in it. -->
  {#if chosen && dragged !== null}<div class="pointer-events-auto absolute inset-x-0 top-full h-16"></div>{/if}
  {#if look?.slot}{@render box('rounded-[10px] border-2 border-dashed border-accent bg-accent/10', look.slot)}{/if}
  {#each look?.guides ?? [] as g, i (i)}{@render box('outline-[0.75px] outline-accent', g)}{/each}
  {#if look?.note && look.at}<output
      class="absolute [translate:-50%_-38px] rounded-sm bg-ink-chip px-2.5 py-1 text-xs whitespace-nowrap text-ink-text"
      style:left={px(look.at.x + look.at.w / 2)}
      style:top={px(look.at.y + look.at.h)}
    >
      {look.note}
    </output>{/if}
  <button
    class={['pointer-events-auto absolute bottom-[calc(100%_+_6px)] -left-1.5 min-h-0 cursor-pointer rounded-t-sm rounded-b-none border-0 bg-accent px-2.5 py-1.25 text-xs font-normal text-white [zoom:var(--inverse,1)] focus-visible:opacity-100 [.free:hover>.layer>&]:opacity-100', !chosen && 'opacity-0']}
    onclick={pick}
  >
    Freeform row
  </button>
  {#if chosen}<button
      class="pointer-events-auto absolute top-[calc(100%_+_6px)] left-1/2 grid h-7 min-h-0 w-15 [translate:-50%_-50%] cursor-ns-resize touch-none place-items-center border-0 bg-transparent p-0 [zoom:var(--inverse,1)]"
      data-edge="row"
      aria-label="Change the row height"
      title="Drag or use the arrow keys"
    >
      <i class="box-border h-2.5 w-9 rounded-sm border-2 border-accent bg-white"></i>
    </button>{/if}
</div>
