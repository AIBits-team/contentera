import { arranger, bottom, shape, unit, type Rect } from './free';
import type { Block } from './site';

const inline = ['left', 'top', 'width', 'height', 'z-index', 'opacity', 'transition'];
/**
 * Measures a freeform row on the canvas and takes over its layout until `end`. Every size is in pixels
 * of the row, whatever the zoom.
 */
export function measure(
  root: HTMLElement,
  options: { saved: Rect[]; blocks: Block[]; gap: number; snap: boolean; extra?: { rect: Rect; block: Block } }
) {
  const frame = root.getBoundingClientRect();
  const width = root.offsetWidth;
  const scale = frame.width / width || 1;
  const nodes = [...root.querySelectorAll<HTMLElement>('.el')].sort((a, b) => +a.dataset.el! - +b.dataset.el!);
  const list: Rect[] = nodes.map((node, i) => {
    const r = node.getBoundingClientRect();
    return {
      x: Math.max(0, (r.left - frame.left) / scale),
      y: Math.max(0, (r.top - frame.top) / scale),
      w: r.width / scale,
      h: r.height / scale,
      ...(options.saved[i]?.over ? { over: true as const } : {})
    };
  });
  const shapes = options.blocks.map((b) => shape(b.kind));
  if (options.extra) {
    list.push(options.extra.rect);
    shapes.push(shape(options.extra.block.kind));
  }
  root.dataset.live = '';
  /** A badge is as wide as its words, whatever its box says. */
  const fixed = (i: number) => shapes[i] !== 'hug' || nodes[i].classList.contains('press');
  const heights = new Map<string, number>();
  function tall(i: number, w: number, h: number) {
    if (shapes[i] === 'fill' || !nodes[i] || !fixed(i)) return h;
    const key = i + ':' + Math.round(w * 10);
    if (!heights.has(key)) {
      const was = nodes[i].style.width;
      nodes[i].style.width = w + 'px';
      heights.set(key, nodes[i].getBoundingClientRect().height / scale);
      nodes[i].style.width = was;
    }
    return heights.get(key)!;
  }
  const words = new Map<number, number>();
  function least(i: number) {
    if (shapes[i] !== 'hug' || !nodes[i]) return shapes[i] === 'fill' ? 72 : 120;
    if (!words.has(i)) {
      const was = nodes[i].style.width;
      nodes[i].style.width = 'max-content';
      words.set(i, Math.ceil(nodes[i].getBoundingClientRect().width / scale));
      nodes[i].style.width = was;
    }
    return words.get(i)!;
  }
  /** Draws an arrangement. `held` is the element under the pointer. */
  function show(next: Rect[], held = -1, height = 0) {
    root.style.height = Math.max(height, bottom(next)) + 'px';
    nodes.forEach((node, i) => {
      const parent = node.parentElement!.closest<HTMLElement>('.el');
      const host = parent && root.contains(parent) ? next[+parent.dataset.el!] : undefined;
      const r = next[i];
      node.style.left = r.x - (host?.x ?? 0) + 'px';
      node.style.top = r.y - (host?.y ?? 0) + 'px';
      if (fixed(i)) node.style.width = r.w + 'px';
      if (shapes[i] === 'fill') node.style.height = r.h + 'px';
      const above = i === held || (held >= 0 && node.contains(nodes[held]));
      node.style.zIndex = above ? '9' : '';
      node.style.opacity = i === held ? '0.88' : '';
      node.style.transition = i === held || host ? 'none' : '';
    });
  }
  function end() {
    delete root.dataset.live;
    root.style.removeProperty('height');
    for (const node of nodes) for (const name of inline) node.style.removeProperty(name);
  }
  const rules = { width, gap: options.gap, shapes, tall, least, snap: options.snap };
  show(list);
  return { width, scale, list, least, show, end, free: arranger({ ...rules, snap: false }), ...arranger(rules) };
}
export type Session = ReturnType<typeof measure>;
/** Saved places in pixels. */
export function pixels(list: Rect[], width: number): Rect[] {
  const f = width / unit;
  return list.map((r) => ({ ...r, x: r.x * f, y: r.y * f, w: r.w * f, h: r.h * f }));
}
