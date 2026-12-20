import { expect, it } from 'vitest';
import { starter, parseSite, section, summary } from './site';
import { row, place, cells, resize, shiftRow, remove } from './grid';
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
it('rejects orphan widgets and invalid actions', () => {
  const s = starter();
  s.pages[0].grids.pop();
  expect(() => parseSite(s)).toThrow();
  const other = starter();
  other.pages[0].blocks[0] = { ...section('Button'), action: 100 };
  expect(() => parseSite(other)).toThrow();
});
