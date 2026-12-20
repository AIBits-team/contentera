import type { Block, WebPage } from './site';
export type Grid = { spans: number[]; counts: number[]; gap: number };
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
export function migrate(blocks: Block[]) {
  return blocks.map(() => row([12], 1));
}
export function parseGrids(raw: unknown, size: number): Grid[] {
  if (!Array.isArray(raw) || !raw.length || raw.length > 40) throw Error('Use 1 to 40 grids.');
  let total = 0;
  const grids = raw.map((g) => {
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
    return { spans: [...g.spans], counts: [...g.counts], gap: g.gap };
  });
  if (total !== size) throw Error('Every widget needs a cell.');
  return grids;
}
// Blocks stay in reading order for the storyboard and scoped AI edits.
export function cells(grids: Grid[]) {
  let start = 0;
  return grids.map((g, r) =>
    g.counts.map((count, c) => {
      const cell = { r, c, start, count, span: g.spans[c] };
      start += count;
      return cell;
    })
  );
}
export type Cell = ReturnType<typeof cells>[number][number];
export function locate(p: WebPage, i: number) {
  return cells(p.grids)
    .flat()
    .find((x) => x.start <= i && i < x.start + x.count)!;
}
export function resize(g: Grid, spans: number[]) {
  const counts = spans.map((_, i) => g.counts[i] ?? 0);
  counts[counts.length - 1] += g.counts.slice(spans.length).reduce((a, b) => a + b, 0);
  g.counts = counts;
  g.spans = spans;
}
export function remove(p: WebPage, i: number) {
  const { r, c } = locate(p, i);
  p.grids[r].counts[c]--;
  return p.blocks.splice(i, 1)[0];
}
export function place(p: WebPage, source: number | Block, cell: Cell, at = cell.start + cell.count) {
  const b = typeof source === 'number' ? remove(p, source) : source;
  if (typeof source === 'number' && source < at) at--;
  p.blocks.splice(at, 0, b);
  p.grids[cell.r].counts[cell.c]++;
  return at;
}
export function shiftRow(p: WebPage, r: number, to: number) {
  const from = cells(p.grids)[r][0].start;
  const [g] = p.grids.splice(r, 1);
  const chunk = p.blocks.splice(
    from,
    g.counts.reduce((a, b) => a + b, 0)
  );
  p.grids.splice(to, 0, g);
  p.blocks.splice(cells(p.grids)[to][0].start, 0, ...chunk);
}
