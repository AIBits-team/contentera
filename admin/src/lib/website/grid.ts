import { parseBand, type Band } from './look';
import { admit, dismiss, parseFree, permute, type Free } from './free';
import type { Block, WebPage } from './site';
export type Grid = {
  Tablet?: number[];
  Phone?: number[];
  spans: number[];
  counts: number[];
  gap: number;
  children?: Grid[][];
  band?: Band;
  /** Elements stand anywhere on the row instead of in columns. */
  free?: Free;
};
export function valid(spans: number[]) {
  return (
    spans.length > 0 &&
    spans.length <= 6 &&
    spans.every((n) => Number.isInteger(n) && n > 0) &&
    spans.reduce((a, b) => a + b, 0) === 12
  );
}
export function row(spans = [12], count = 0): Grid {
  return { spans, counts: spans.map((_, i) => (i ? 0 : count)), gap: 16 };
}
/** An empty row for elements that stand anywhere, with some height to drop them in. */
export function freeRow(): Grid {
  return { ...row(), free: { Desktop: [], min: { Desktop: 2800 } } };
}
export function migrate(blocks: Block[]) {
  return blocks.map(() => row([12], 1));
}
export function parseGrids(raw: unknown, size: number): Grid[] {
  if (!Array.isArray(raw) || !raw.length || raw.length > 40) throw Error('Use 1 to 40 grids.');
  let total = 0;
  let remaining = 40;
  function read(items: unknown, depth: number): Grid[] {
    if (!Array.isArray(items) || items.length > remaining || depth > 4)
      throw Error('Use up to 40 grids and four levels.');
    remaining -= items.length;
    return items.map((g) => {
      if (
        !g ||
        !Array.isArray(g.spans) ||
        !valid(g.spans) ||
        !Array.isArray(g.counts) ||
        g.counts.length !== g.spans.length ||
        !Number.isInteger(g.gap) ||
        g.gap < 0 ||
        g.gap > 64
      )
        throw Error('Invalid grid.');
      for (const n of g.counts) {
        if (!Number.isInteger(n) || n < 0) throw Error('Invalid cell.');
        total += n;
      }
      const grid: Grid = { spans: [...g.spans], counts: [...g.counts], gap: g.gap };
      for (const device of ['Tablet', 'Phone'] as const) {
        const widths = g[device];
        if (widths === undefined) continue;
        if (
          !Array.isArray(widths) ||
          widths.length !== grid.spans.length ||
          (!valid(widths) && !widths.every((n) => n === 12))
        )
          throw Error('Invalid responsive grid.');
        grid[device] = [...widths];
      }
      const band = depth === 1 ? parseBand(g.band) : undefined;
      if (band) grid.band = band;
      if (g.children !== undefined) {
        if (!Array.isArray(g.children) || g.children.length !== g.counts.length)
          throw Error('Invalid nested grid.');
        grid.children = g.children.map((group: unknown) => read(group, depth + 1));
        if (!grid.children?.some((group) => group.length)) delete grid.children;
      }
      if (g.free !== undefined) {
        if (depth > 1 || grid.spans.length > 1 || grid.children) throw Error('Invalid freeform row.');
        grid.free = parseFree(g.free, grid.counts[0]);
      }
      return grid;
    });
  }
  const grids = read(raw, 1);
  if (total !== size) throw Error('Every widget needs a cell.');
  return grids;
}
// Blocks stay in reading order for the storyboard and scoped AI edits.
export type Cell = { r: number; c: number; start: number; count: number; span: number; children: number[] };
export function rows(grids: Grid[]) {
  const result: {
    grid: Grid;
    siblings: Grid[];
    index: number;
    start: number;
    size: number;
    group: Cell[];
  }[] = [];
  let start = 0;
  function visit(siblings: Grid[]): number[] {
    return siblings.map((grid, index) => {
      const r = result.length;
      const entry = { grid, siblings, index, start, size: 0, group: [] as Cell[] };
      result.push(entry);
      entry.group = grid.counts.map((count, c) => {
        const cell: Cell = { r, c, start, count, span: grid.spans[c], children: [] };
        start += count;
        cell.children = visit(grid.children?.[c] ?? []);
        return cell;
      });
      entry.size = start - entry.start;
      return r;
    });
  }
  visit(grids);
  return result;
}
export function cells(grids: Grid[]) {
  return rows(grids).map((x) => x.group);
}
export function nest(grids: Grid[], cell: Cell, spans: number[]) {
  const g = rows(grids)[cell.r].grid;
  if (g.free) throw Error('A freeform row holds elements, not columns. Add the columns as a new row.');
  g.children ??= g.spans.map(() => []);
  const child = row(spans);
  g.children[cell.c].push(child);
  return rows(grids).findIndex((x) => x.grid === child);
}
export function balance(spans: number[], i: number, width: number) {
  const next = [...spans],
    sum = next[i] + next[i + 1];
  next[i] = Math.max(1, Math.min(sum - 1, Math.round(width)));
  next[i + 1] = sum - next[i];
  return next;
}
export function locate(p: WebPage, i: number) {
  return cells(p.grids)
    .flat()
    .find((x) => x.start <= i && i < x.start + x.count)!;
}
export function resize(g: Grid, spans: number[]) {
  if (g.free) throw Error('A freeform row has no columns.');
  if (g.children) {
    if (spans.length < g.spans.length) throw Error('Move nested grids before removing columns.');
    g.children = spans.map((_, i) => g.children?.[i] ?? []);
  }
  const counts = spans.map((_, i) => g.counts[i] ?? 0);
  counts[counts.length - 1] += g.counts.slice(spans.length).reduce((a, b) => a + b, 0);
  g.counts = counts;
  if (g.spans.length !== spans.length) {
    delete g.Tablet;
    delete g.Phone;
  }
  g.spans = spans;
}
export function remove(p: WebPage, i: number) {
  const { r, c, start } = locate(p, i);
  const { grid } = rows(p.grids)[r];
  grid.counts[c]--;
  if (grid.free) dismiss(grid.free, i - start);
  return p.blocks.splice(i, 1)[0];
}
export function place(p: WebPage, source: number | Block, cell: Cell, at = cell.start + cell.count) {
  const b = typeof source === 'number' ? remove(p, source) : source;
  if (typeof source === 'number' && source < at) at--;
  p.blocks.splice(at, 0, b);
  const { grid, start } = rows(p.grids)[cell.r];
  grid.counts[cell.c]++;
  if (grid.free) admit(grid.free, at - start, b.kind, grid.gap);
  return at;
}
/** Puts the elements of a freeform row in another order. Their places move with them. */
export function rearrange(p: WebPage, r: number, order: number[]) {
  const { grid, start, size } = rows(p.grids)[r];
  const chunk = p.blocks.slice(start, start + size);
  p.blocks.splice(start, size, ...order.map((i) => chunk[i]));
  permute(grid.free!, order);
}
/** Moves an element to the position of another one. Returns where it is now. */
export function move(p: WebPage, i: number, j: number) {
  const from = locate(p, i),
    to = locate(p, j);
  const layout = rows(p.grids);
  const free = [from, to].map((cell) => layout[cell.r].grid.free);
  if (free[0] && from.r === to.r) {
    const order = [...Array(from.count).keys()];
    order.splice(j - from.start, 0, order.splice(i - from.start, 1)[0]);
    rearrange(p, from.r, order);
    free[0].own = true;
  } else if (free.some(Boolean)) return place(p, i, to, i < j ? j : j + 1);
  else p.blocks.splice(j, 0, p.blocks.splice(i, 1)[0]);
  return j;
}
export function shiftRow(p: WebPage, r: number, to: number) {
  const { start, size, siblings, index, grid } = rows(p.grids)[r];
  const chunk = p.blocks.splice(start, size);
  siblings.splice(index, 1);
  siblings.splice(to, 0, grid);
  const updated = rows(p.grids);
  const pos = updated.findIndex((e) => e.grid === grid);
  p.blocks.splice(updated[pos].start, 0, ...chunk);
  return pos;
}
/** Site header rows render before the main landmark and footer rows after it. */
export function regions(grids: Grid[], blocks: Block[]) {
  const roots = rows(grids).filter((r) => r.siblings === grids);
  const holds = (r: (typeof roots)[number], kinds: string[]) =>
    r.size > 0 && blocks.slice(r.start, r.start + r.size).every((b) => kinds.includes(b.kind));
  let lead = 0,
    tail = roots.length;
  while (lead < roots.length && holds(roots[lead], ['Header', 'Menu', 'Logo', 'Flash banner'])) lead++;
  while (tail > lead && holds(roots[tail - 1], ['Footer', 'Popup', 'Floating button'])) tail--;
  return { lead, tail };
}
