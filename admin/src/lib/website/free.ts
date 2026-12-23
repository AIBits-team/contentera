import type { Kind } from './site';
/**
 * A freeform row. Every element has a box on the row, measured in ten-thousandths of the row's width,
 * heights included, so the whole arrangement grows and shrinks with the screen.
 */
export type Box = { x: number; y: number; w: number; h: number };
export type Rect = Box & {
  /** Sits on top of others instead of pushing them away. Set on Desktop, used on every screen. */
  over?: true;
};
export type Free = {
  Desktop: Rect[];
  /** Only when someone arranged this screen by hand. Otherwise it follows Desktop. */
  Tablet?: Rect[];
  Phone?: Rect[];
  /** The least height of the row for each screen. */
  min?: Partial<Record<Screen, number>>;
  /** Someone chose the order for phones, so it no longer follows the arrangement. */
  own?: true;
};
export type Screen = 'Desktop' | 'Tablet' | 'Phone';
export const unit = 10000;
const screens = ['Desktop', 'Tablet', 'Phone'] as const;

/** `fill` takes the height of its box, `hug` is as wide as its words, `flow` is as high as its content. */
export type Shape = 'fill' | 'hug' | 'flow';
export function shape(kind: Kind): Shape {
  return kind === 'Image' ? 'fill' : ['Button', 'Badge', 'Icon'].includes(kind) ? 'hug' : 'flow';
}
const small: Partial<Record<Kind, [number, number]>> = {
  Image: [3500, 2400],
  Heading: [4200, 500],
  Text: [3500, 1000],
  Button: [1800, 420],
  Badge: [1000, 340],
  Icon: [600, 340],
  Caption: [3000, 300],
  Card: [3000, 2000]
};
/** The box of a new element, in the row's units. */
export function fresh(kind: Kind): Rect {
  const [w, h] = small[kind] ?? [6000, 1200];
  return { x: 0, y: 0, w, h, ...(kind === 'Badge' ? { over: true as const } : {}) };
}

const whole = (n: unknown, low: number, high: number): n is number =>
  Number.isInteger(n) && (n as number) >= low && (n as number) <= high;
export function parseFree(raw: unknown, count: number): Free | undefined {
  if (raw === undefined) return;
  if (!raw || typeof raw !== 'object') throw Error('Invalid freeform row.');
  const source = raw as Record<string, unknown>;
  const read = (list: unknown, top: boolean): Rect[] => {
    if (!Array.isArray(list) || list.length !== count) throw Error('Every element of a freeform row needs a place.');
    return list.map((r) => {
      if (
        !r ||
        !whole(r.x, 0, unit) ||
        !whole(r.w, 1, unit - r.x) ||
        !whole(r.y, 0, 50 * unit) ||
        !whole(r.h, 0, 20 * unit)
      )
        throw Error('Invalid place in a freeform row.');
      return { x: r.x, y: r.y, w: r.w, h: r.h, ...(top && r.over === true ? { over: true as const } : {}) };
    });
  };
  const free: Free = { Desktop: read(source.Desktop, true) };
  for (const s of ['Tablet', 'Phone'] as const) if (source[s] !== undefined) free[s] = read(source[s], false);
  const min: Free['min'] = {};
  for (const s of screens) {
    const n = (source.min as Free['min'])?.[s];
    if (n === undefined || n === 0) continue;
    if (!whole(n, 0, 20 * unit)) throw Error('Invalid row height.');
    min[s] = n;
  }
  if (Object.keys(min).length) free.min = min;
  if (source.own === true) free.own = true;
  return free;
}

/** Runs the same change on the places of every screen, so they stay in step with the elements. */
function every(free: Free, edit: (list: Rect[], screen: Screen) => Rect[]) {
  for (const s of screens) if (free[s]) free[s] = edit(free[s], s);
}
export const bottom = (list: Box[]) => list.reduce((m, r) => Math.max(m, r.y + r.h), 0);
/** Adds a place for a new element, below the others unless the screen's place is given. */
export function admit(free: Free, at: number, kind: Kind, gap: number) {
  every(free, (list, screen) => {
    const r = fresh(kind);
    if (screen !== 'Desktop') delete r.over;
    if (screen === 'Phone') {
      const w = shape(kind) === 'hug' ? 5000 : unit;
      r.h = Math.round((r.h * w) / r.w);
      r.w = w;
    }
    // About the gap on a computer. The editor sets the exact place once it has measured the element.
    r.y = list.length ? bottom(list) + Math.round(gap * 8) : 0;
    return list.toSpliced(at, 0, r);
  });
}
export function dismiss(free: Free, at: number) {
  every(free, (list) => list.toSpliced(at, 1));
}
/** `order` lists the old positions in their new order. */
export function permute(free: Free, order: number[]) {
  every(free, (list) => order.map((i) => list[i]));
}

const inside = (r: Box, x: number, y: number) => x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h;
/** For each overlapping element the one under its centre, which it stays attached to. */
export function hosts(list: Rect[]): (number | undefined)[] {
  return list.map((r) => {
    if (!r.over) return;
    const on = list.findIndex((o) => !o.over && inside(o, r.x + r.w / 2, r.y + r.h / 2));
    return on < 0 ? undefined : on;
  });
}
/**
 * The order people read the row in: bands from top to bottom, and columns from left to right inside a
 * band. Overlapping elements follow the one they are attached to.
 */
export function reading(list: Rect[]): number[] {
  const cut = (ids: number[], at: 'x' | 'y', size: 'w' | 'h') => {
    const out: number[][] = [];
    let end = -Infinity;
    for (const i of ids.toSorted((a, b) => list[a][at] - list[b][at])) {
      if (list[i][at] >= end - 1) out.push([]);
      out.at(-1)!.push(i);
      end = Math.max(end, list[i][at] + list[i][size]);
    }
    return out;
  };
  const read = (ids: number[]): number[] => {
    if (ids.length < 2) return ids;
    const bands = cut(ids, 'y', 'h');
    if (bands.length > 1) return bands.flatMap(read);
    const columns = cut(ids, 'x', 'w');
    if (columns.length > 1) return columns.flatMap(read);
    return ids.toSorted((a, b) => list[a].y - list[b].y || list[a].x - list[b].x);
  };
  const on = hosts(list);
  const loose = (i: number) => list[i].over && on[i] === undefined;
  const all = [...list.keys()];
  const result = read(all.filter((i) => !list[i].over)).flatMap((i) => [i, ...all.filter((k) => on[k] === i)]);
  for (const i of all.filter(loose)) {
    const at = result.findIndex((k) => !list[k].over && list[k].y > list[i].y);
    result.splice(at < 0 ? result.length : at, 0, i);
  }
  return result;
}

/** Grid lines through every edge. A line of rows grows when words at its end need more room. */
export function tracks(list: Rect[], shapes: Shape[], skip: (number | undefined)[]) {
  const shown = list.flatMap((r, i) => (skip[i] === undefined ? [{ r, i }] : []));
  const lines = (edges: number[]) => [...new Set(edges)].sort((a, b) => a - b);
  const xs = lines([0, unit, ...shown.flatMap(({ r }) => [r.x, r.x + r.w])]);
  const ys = lines([0, ...shown.flatMap(({ r }) => [r.y, r.y + Math.max(1, r.h)])]);
  const soft = new Set(shown.flatMap(({ r, i }) => (shapes[i] === 'fill' ? [] : [r.y + Math.max(1, r.h)])));
  const areas: (string | undefined)[] = list.map(() => undefined);
  for (const { r, i } of shown)
    areas[i] = [
      ys.indexOf(r.y),
      xs.indexOf(r.x),
      ys.indexOf(r.y + Math.max(1, r.h)),
      xs.indexOf(r.x + r.w)
    ]
      .map((n) => n + 1)
      .join('/');
  return {
    columns: xs.slice(1).map((x, i) => 'minmax(0,' + (x - xs[i]) + 'fr)').join(' '),
    rows: ys
      .slice(1)
      .map((y, i) => {
        const size = (y - ys[i]) / 100 + 'cqw';
        return soft.has(y) ? 'minmax(' + size + ',auto)' : size;
      })
      .join(' '),
    areas
  };
}
/** How far a button may stretch for its label before it meets a neighbour, as a share of its own width. */
function room(list: Rect[], i: number) {
  const r = list[i];
  const beside = list.filter((o, k) => k !== i && !o.over && o.y < r.y + r.h && r.y < o.y + o.h);
  const free = leftward(r)
    ? r.x + r.w - Math.max(0, ...beside.filter((o) => o.x + o.w <= r.x).map((o) => o.x + o.w + 100))
    : Math.min(unit, ...beside.filter((o) => o.x >= r.x + r.w).map((o) => o.x - 100)) - r.x;
  return Math.max(1, free / r.w);
}
/** Elements on the right side of the row keep their right edge when they get wider. */
export const leftward = (r: Box) => r.x + r.w / 2 > 0.6 * unit;
const percent = (n: number) => Math.round(n * 100) / 100 + '%';
/** The variables that Freeform.svelte turns into a layout: `d` for Desktop, `t` for Tablet, `p` for Phone. */
export function styles(free: Free, shapes: Shape[]) {
  const on = hosts(free.Desktop);
  const row: string[] = [];
  const parts = free.Desktop.map(() => [] as string[]);
  for (const screen of screens) {
    const list = free[screen];
    const key = screen[0].toLowerCase();
    const min = free.min?.[screen];
    if (min) row.push('--' + key + 'min:' + min / 100 + 'cqw');
    if (!list) continue;
    const { columns, rows, areas } = tracks(list, shapes, on);
    row.push('--' + key + 'c:' + columns, '--' + key + 'r:' + rows);
    list.forEach((r, i) => {
      const host = on[i];
      if (host === undefined) {
        parts[i].push('--' + key + 'a:' + areas[i]);
        if (shapes[i] === 'hug') parts[i].push('--' + key + 'm:' + percent(100 * room(list, i)));
      }
      else {
        const o = list[host];
        parts[i].push(
          '--' + key + 'x:' + percent((100 * (r.x - o.x)) / o.w),
          '--' + key + 'y:' + percent((100 * (r.y - o.y)) / Math.max(1, o.h)),
          '--' + key + 'w:' + percent((100 * r.w) / o.w)
        );
      }
      if (shapes[i] === 'fill') parts[i].push('--' + key + 'h:' + r.w + '/' + Math.max(1, r.h));
    });
  }
  // Stacked on a phone, a picture is neither a thin strip nor a tower, and a badge stays inside its picture.
  free.Desktop.forEach((r, i) => {
    const host = on[i];
    if (shapes[i] === 'fill') parts[i].push('--sh:' + Math.min(2, Math.max(0.9, r.w / Math.max(1, r.h))).toFixed(3));
    if (host === undefined) return;
    const o = free.Desktop[host];
    const share = (at: number, room: number) =>
      percent(room <= 0 ? 0 : Math.min(100, Math.max(0, (100 * at) / room)));
    parts[i].push('--sx:' + share(r.x - o.x, o.w - r.w), '--sy:' + share(r.y - o.y, o.h - r.h));
  });
  return { on, row: row.join(';'), parts: parts.map((p) => p.join(';')) };
}

/* ---------------------------------------------- Editing, in pixels ---------------------------------------------- */

const hits = (a: Box, b: Box, g: number) =>
  a.x < b.x + b.w + g - 0.5 && b.x < a.x + a.w + g - 0.5 && a.y < b.y + b.h + g - 0.5 && b.y < a.y + a.h + g - 0.5;
const across = (a: Box, b: Box) => a.x < b.x + b.w - 1 && b.x < a.x + a.w - 1;
const right = (r: Box) => r.x + r.w;
const base = (r: Box) => r.y + r.h;
const clamp = (n: number, low: number, high: number) => Math.max(low, Math.min(high, n));
export type Edge = 'n' | 'e' | 's' | 'w' | 'ne' | 'nw' | 'se' | 'sw';
export type Guide = { x: number; y: number; w: number; h: number };
export type Rules = {
  width: number;
  gap: number;
  shapes: Shape[];
  /** The height an element needs at a width. */
  tall: (i: number, width: number, height: number) => number;
  /** The least width of an element. */
  least: (i: number) => number;
  snap?: boolean;
};
/** Moves and resizes elements, and keeps the others out of the way. Nothing here changes its input. */
export function arranger({ width: W, gap: G, shapes, tall, least, snap = true }: Rules) {
  const solid = (list: Rect[]) => [...list.keys()].filter((i) => !list[i].over);
  /** After a size changed: elements below keep their distance to what is above them. */
  function reflow(from: Rect[], next: Rect[]) {
    const out = next.map((r, i) => ({ ...r, h: tall(i, r.w, r.h) }));
    const ids = solid(next).sort((a, b) => from[a].y - from[b].y);
    for (const k of ids) {
      const above = ids.filter(
        (o) => o !== k && base(from[o]) <= from[k].y + 1 && (across(from[o], from[k]) || across(out[o], out[k]))
      );
      if (!above.length) continue;
      const near = above.filter((o) => across(from[o], from[k])).sort((a, b) => base(from[b]) - base(from[a]))[0];
      let y = near === undefined ? from[k].y : base(out[near]) + from[k].y - base(from[near]);
      for (const o of above)
        y = Math.max(y, base(out[o]) + (across(from[o], from[k]) ? Math.min(G, from[k].y - base(from[o])) : G));
      out[k].y = y;
    }
    return out;
  }
  /** Moves elements down until none touch. `first` keeps its place. */
  function push(list: Rect[], first = -1) {
    const out = list.slice();
    const done = first >= 0 && !list[first].over ? [first] : [];
    for (const k of solid(list)
      .filter((i) => i !== first)
      .sort((a, b) => list[a].y - list[b].y || list[a].x - list[b].x)) {
      const r = { ...out[k] };
      for (let i = 0; i <= done.length; i++) {
        const o = done.find((d) => hits(r, out[d], Math.min(G, 8)));
        if (o === undefined) break;
        r.y = base(out[o]) + G;
      }
      out[k] = r;
      done.push(k);
    }
    return out;
  }
  /** Overlapping elements follow what they are attached to. */
  function attach(from: Rect[], list: Rect[], skip = -1) {
    const on = hosts(from);
    return list.map((r, i) => {
      const host = on[i];
      if (host === undefined || i === skip) return r;
      const was = from[host],
        o = list[host];
      const x = o.x + ((from[i].x + from[i].w / 2 - was.x) / was.w) * o.w - r.w / 2;
      const y = o.y + ((from[i].y + from[i].h / 2 - was.y) / Math.max(1, was.h)) * o.h - r.h / 2;
      return { ...r, x: clamp(x, 0, W - r.w), y: Math.max(0, y) };
    });
  }
  /** Puts an element down. It slips beside or below what it touches, and the others make room. */
  function land(from: Rect[], id: number, r: Box) {
    const a: Rect = { ...from[id], ...r };
    if (a.over) return from.with(id, a);
    const others = solid(from).filter((i) => i !== id);
    for (let i = 0; i < 10; i++) {
      const moved = others
        .map((k) => from[k])
        .filter((b) => hits(a, b, 0))
        .sort((p, q) => p.y - q.y)
        .some((b) => {
          const shared = Math.min(right(a), right(b)) - Math.max(a.x, b.x);
          const side = a.x + a.w / 2 > b.x + b.w / 2 ? right(b) + G : b.x - G - a.w;
          if (i < 4 && shared <= 0.25 * Math.min(a.w, b.w) && side >= 0 && side + a.w <= W) {
            a.x = side;
            return true;
          }
          if (a.y > b.y + b.h / 2) {
            a.y = base(b) + G;
            return true;
          }
          return false;
        });
      if (!moved) break;
    }
    return push(from.with(id, a), id);
  }
  /** A wider element first makes its neighbours narrower. If they have no room left, they move below. */
  function grow(from: Rect[], id: number, size: Box) {
    const r: Rect = { ...from[id], ...size };
    r.h = tall(id, r.w, r.h);
    const next = from.with(id, r);
    if (r.over) return next;
    const b = from[id];
    const top = Math.min(b.y, r.y),
      low = Math.max(base(b), base(r));
    const beside = solid(from).filter((o) => o !== id && from[o].y < low && base(from[o]) > top);
    function yields(ids: number[], after: boolean) {
      const out = new Map<number, Rect>();
      for (const o of ids) {
        const n = { ...from[o] };
        const flexible = shapes[o] !== 'hug';
        if (after) {
          const start = right(r) + G,
            end = right(n);
          if (n.x >= start) continue;
          n.x = start;
          if (flexible) n.w = end - start;
          if (n.w < least(o) || right(n) > W + 0.5) return [];
        } else {
          const end = r.x - G;
          if (right(n) <= end) continue;
          if (flexible) n.w = end - n.x;
          else n.x = end - n.w;
          if (n.w < least(o) || n.x < 0) return [];
        }
        out.set(o, n);
      }
      return [...out];
    }
    for (const [o, n] of [
      ...yields(beside.filter((o) => from[o].x >= right(b) - 1), true),
      ...yields(beside.filter((o) => right(from[o]) <= b.x + 1), false)
    ])
      next[o] = n;
    return push(reflow(from, next), id);
  }
  function lineUp(from: Rect[], id: number, r: Box, xs: number[], ys: number[]) {
    if (!snap) return { dx: 0, dy: 0, guides: [] as Guide[] };
    const on = hosts(from);
    const others = from.filter((_, i) => i !== id && on[i] !== id);
    type Target = { at: number; o?: Rect };
    const tx: Target[] = [{ at: 0 }, { at: W / 2 }, { at: W }];
    const ty: Target[] = [];
    for (const o of others) {
      tx.push({ at: o.x, o }, { at: o.x + o.w / 2, o }, { at: right(o), o });
      ty.push({ at: o.y, o }, { at: o.y + o.h / 2, o }, { at: base(o), o });
    }
    const nearest = (points: number[], targets: Target[]) =>
      points
        .flatMap((p) => targets.map((t) => ({ ...t, d: t.at - p })))
        .filter((t) => Math.abs(t.d) <= 6)
        .sort((a, b) => Math.abs(a.d) - Math.abs(b.d))[0];
    const bx = nearest(xs, tx),
      by = nearest(ys, ty);
    const n = { ...r, x: r.x + (bx?.d ?? 0), y: r.y + (by?.d ?? 0) };
    const guides: Guide[] = [];
    if (bx) {
      const o = bx.o ?? { y: 0, h: bottom(from) };
      const y = Math.min(o.y, n.y);
      guides.push({ x: bx.at, y, w: 0, h: Math.max(o.y + o.h, base(n)) - y });
    }
    if (by?.o) {
      const x = Math.min(by.o.x, n.x);
      guides.push({ x, y: by.at, w: Math.max(right(by.o), right(n)) - x, h: 0 });
    }
    return { dx: bx?.d ?? 0, dy: by?.d ?? 0, guides };
  }
  /** `raw` is where the pointer holds the element, `list` how the row looks once it is let go. */
  function drag(from: Rect[], id: number, dx: number, dy: number) {
    const b = from[id];
    const keep = (x: number, y: number) => ({ ...b, x: clamp(x, 0, W - b.w), y: Math.max(0, y) });
    const r = keep(b.x + dx, b.y + dy);
    const s = lineUp(from, id, r, [r.x, r.x + r.w / 2, right(r)], [r.y, r.y + r.h / 2, base(r)]);
    const raw = keep(r.x + s.dx, r.y + s.dy);
    return { raw, guides: s.guides, list: attach(from, land(from, id, raw), id) };
  }
  /** A small step, for the arrow keys. It pushes others instead of slipping beside them. */
  function nudge(from: Rect[], id: number, dx: number, dy: number) {
    const b = from[id];
    const r = { ...b, x: clamp(b.x + dx, 0, W - b.w), y: Math.max(0, b.y + dy) };
    return { list: attach(from, push(from.with(id, r), id), id) };
  }
  function resize(from: Rect[], id: number, edge: Edge, dx: number, dy: number) {
    const b = from[id];
    const corner = edge.length > 1;
    const [n, e, s, w] = ['n', 'e', 's', 'w'].map((k) => edge.includes(k));
    let r = { x: b.x, y: b.y, w: b.w, h: b.h };
    const pull = (mx: number, my: number) => {
      if (e) r.w += mx;
      if (w) r = { ...r, x: r.x + mx, w: r.w - mx };
      if (s && !corner) r.h += my;
      if (n && !corner) r = { ...r, y: r.y + my, h: r.h - my };
    };
    pull(dx, dy);
    const line = lineUp(
      from,
      id,
      r,
      e ? [right(r)] : w ? [r.x] : [],
      corner ? [] : s ? [base(r)] : n ? [r.y] : []
    );
    pull(line.dx, line.dy);
    const min = Math.min(least(id), b.w);
    if (e) r.w = clamp(r.w, min, W - r.x);
    if (w) {
      r.w = clamp(r.w, min, right(b));
      r.x = right(b) - r.w;
    }
    if (corner) {
      r.h = Math.max(48, (b.h * r.w) / b.w);
      if (n) r.y = Math.max(0, base(b) - r.h);
    } else if (s) r.h = Math.max(48, r.h);
    else if (n) {
      const above = b.over ? [] : solid(from).filter((o) => o !== id && across(from[o], b) && base(from[o]) <= b.y + 1);
      const roof = Math.min(b.y, Math.max(0, ...above.map((o) => base(from[o]) + G)));
      r.y = clamp(r.y, roof, base(b) - 48);
      r.h = base(b) - r.y;
    }
    const list = attach(from, grow(from, id, r), id);
    return { raw: list[id], guides: line.guides, list };
  }
  /** Closes the space between elements, or changes the usual space to a new one. */
  function pack(from: Rect[], was?: number) {
    const out = from.map((r) => ({ ...r }));
    const done: number[] = [];
    for (const k of solid(from).sort((a, b) => from[a].y - from[b].y)) {
      const above = done.filter((o) => across(from[o], from[k]));
      if (above.length)
        out[k].y = Math.max(
          ...above.map(
            (o) => base(out[o]) + (was === undefined ? G : Math.max(0, from[k].y - base(from[o]) + G - was))
          )
        );
      else if (was === undefined) out[k].y = 0;
      done.push(k);
    }
    return attach(from, push(out));
  }
  return { reflow, push, attach, land, grow, drag, nudge, resize, pack };
}
/** From pixels on a row of `width` to the units that are saved. */
export function store(list: Rect[], width: number): Rect[] {
  const f = unit / width;
  return list.map((r) => {
    const x = clamp(Math.round(r.x * f), 0, unit - 1);
    return {
      x,
      y: Math.max(0, Math.round(r.y * f)),
      w: clamp(Math.round((r.x + r.w) * f) - x, 1, unit - x),
      h: Math.max(0, Math.round(r.h * f)),
      ...(r.over ? { over: true as const } : {})
    };
  });
}
