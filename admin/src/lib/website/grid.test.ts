import { expect, it } from 'vitest';
import { starter, parseSite, section, summary } from './site';
import { rows, nest, balance, row, place, cells, resize, shiftRow, remove } from './grid';
it('opens legacy documents without changing their content or links', () => {
  const s = starter();
  const legacy = JSON.parse(JSON.stringify(s));
  legacy.version = 1;
  for (const p of legacy.pages) delete p.grids;
  expect(parseSite(legacy)).toEqual(s);
  expect(legacy.pages[0].grids).toBeUndefined();
});
it('handles insertion, movement, shrinking and row order without losing widgets', () => {
  const s = starter(),
    initial = parseSite(s),
    p = s.pages[0];
  p.grids.splice(1, 0, row([3, 6, 3]));
  place(p, section('Heading'), cells(p.grids)[1][1]);
  place(p, 0, cells(p.grids)[1][2]);
  expect(p.grids[1].counts).toEqual([0, 1, 1]);
  resize(p.grids[1], [12]);
  expect(p.grids[1].counts).toEqual([2]);
  shiftRow(p, 1, 3);
  expect(p.blocks.map((b) => b.kind)).toEqual(['Articles', 'Newsletter', 'Heading', 'Hero']);
  remove(p, 2);
  expect(parseSite(s)).toEqual(s);
  expect(summary(initial, s)).toContain('Change layout on Home');
});
it.each([
  [0, 12],
  [1, 2],
  [6.5, 5.5],
  [-1, 13]
])('rejects invalid widths %i and %i', (a, b) => {
  const s = starter();
  s.pages[0].grids.push(row([a, b]));
  expect(() => parseSite(s)).toThrow();
});
it('preserves device widths on resize and clears them when the column count changes', () => {
  const s = starter();
  const g = row([6, 6]);
  s.pages[0].grids.push(g);
  g.Tablet = [7, 5];
  g.Phone = [12, 12];
  resize(g, [3, 9]);
  expect(parseSite(s).pages[0].grids.at(-1)).toEqual(g);
  resize(g, [12]);
  expect(g.Phone).toBeUndefined();
  expect(g.Tablet).toBeUndefined();
});
it('rejects orphan widgets and invalid actions', () => {
  const s = starter();
  s.pages[0].grids.pop();
  expect(() => parseSite(s)).toThrow();
  const other = starter();
  other.pages[0].blocks[0] = { ...section('Button'), action: 100 };
  expect(() => parseSite(other)).toThrow();
});

it('preserves nested reading order across moves and resizing', () => {
  const s = starter(),
    p = s.pages[0];
  const child = nest(p.grids, cells(p.grids)[0][0], [6, 6]);
  place(p, section('Text', 'Right'), cells(p.grids)[child][1]);
  place(p, section('Text', 'Left'), cells(p.grids)[child][0]);
  expect(p.blocks.slice(1, 3).map((b) => b.heading)).toEqual(['Left', 'Right']);
  expect(rows(p.grids)[0].size).toBe(3);
  expect(shiftRow(p, 0, 2)).toBe(2);
  expect(p.blocks.slice(-2).map((b) => b.heading)).toEqual(['Left', 'Right']);
  const upgraded = parseSite(s);
  expect(upgraded).toEqual({ ...s, version: 3 });
  expect(parseSite(upgraded)).toEqual(upgraded);
  expect(() => resize(p.grids[2], [12])).not.toThrow();
  expect(balance([3, 6, 3], 1, 10)).toEqual([3, 8, 1]);
  expect(balance([3, 6, 3], 0, 0)).toEqual([1, 8, 3]);
});
it('limits nested grid depth and validates saved templates', () => {
  const s = starter(),
    p = s.pages[0];
  s.widgets = [{ name: 'CTA', block: { ...section('Button'), action: 1 } }];
  expect(parseSite(s).widgets?.[0].block.action).toBeUndefined();
  s.widgets.push({ name: 'cta', block: section('Text') });
  expect(() => parseSite(s)).toThrow(/unique widget/);
  delete s.widgets;
  for (let i = 0; i < 4; i++) nest(p.grids, cells(p.grids)[i][0], [12]);
  expect(() => parseSite(s)).toThrow(/four levels/);
});
