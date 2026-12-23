import { describe, expect, it } from 'vitest';
import { arranger, bottom, reading, store, styles, unit, type Edge, type Rect, type Shape } from './free';
import { cells, freeRow, move, nest, place, remove, resize, row } from './grid';
import { editableSite, parseSite, section, starter, summary } from './site';

// Heading, text and button on the left. Picture, small picture and caption on the right. A badge on the picture.
const shapes: Shape[] = ['flow', 'flow', 'hug', 'fill', 'fill', 'flow', 'hug'];
const [heading, text, button, picture, second, caption, badge] = shapes.keys();
const area = [0, 340 * 143, 0, 0, 0, 180 * 75, 0].with(text, 316 * 79);
const start: Rect[] = [
  { x: 0, y: 36, w: 340, h: 143 },
  { x: 0, y: 196, w: 316, h: 79 },
  { x: 0, y: 291, w: 160, h: 48 },
  { x: 376, y: 0, w: 376, h: 300 },
  { x: 376, y: 316, w: 180, h: 132 },
  { x: 572, y: 318, w: 180, h: 75 },
  { x: 336, y: 244, w: 94, h: 34, over: true }
];
const rules = {
  width: 752,
  gap: 16,
  shapes,
  // Words keep their area: narrower text is higher.
  tall: (i: number, w: number, h: number) => (shapes[i] === 'flow' ? Math.ceil(area[i] / w) : h),
  least: (i: number) => ({ fill: 72, hug: start[i].w, flow: 120 })[shapes[i]]
};
const plain = arranger({ ...rules, snap: false });
function clashes(list: Rect[]) {
  const out: string[] = [];
  list.forEach((a, i) =>
    list.forEach((b, j) => {
      if (i < j && !a.over && !b.over && a.x < b.x + b.w - 1 && b.x < a.x + a.w - 1 && a.y < b.y + b.h - 1 && b.y < a.y + a.h - 1)
        out.push(i + '/' + j);
    })
  );
  return out;
}

describe('arranging', () => {
  it('narrows the words beside a picture that gets wider, and moves the badge with it', () => {
    const { list } = plain.resize(start, picture, 'w', -90, 0);
    expect(list[picture].x).toBe(286);
    expect(list[heading].w).toBe(270);
    expect(list[text].w).toBe(270);
    expect(list[text].h).toBeGreaterThan(79);
    expect(list[text].y - list[heading].y - list[heading].h).toBeCloseTo(17, 0);
    expect(list[badge].x).toBeLessThan(start[badge].x);
    expect(clashes(list)).toEqual([]);
  });
  it('moves words below when they have no room left', () => {
    const { list } = plain.resize(start, picture, 'w', -330, 0);
    expect(list[text].w).toBe(316);
    expect(list[text].y).toBeGreaterThanOrEqual(300);
    expect(clashes(list)).toEqual([]);
  });
  it('brings the elements below along when a picture gets shorter', () => {
    const { list } = plain.resize(start, picture, 's', 0, -80);
    expect(list[second].y).toBe(236);
    expect(list[heading].y).toBe(36);
  });
  it('drops an element where it is let go and moves the others out of the way', () => {
    const { list, raw } = plain.drag(start, button, 420, 60);
    // It touched the caption's edge, so it stands beside it.
    expect(raw.x).toBe(420);
    expect(list[button]).toEqual({ ...raw, x: 396 });
    expect(list[second].y).toBeGreaterThan(raw.y);
    expect(clashes(list)).toEqual([]);
  });
  it('slips below what it mostly covers from underneath', () => {
    const { list } = plain.drag(start, heading, 380, 190);
    expect(list[heading].y).toBe(316);
    expect(clashes(list)).toEqual([]);
  });
  it('lines up with a nearby edge and shows where', () => {
    const { raw, guides } = arranger(rules).drag(start, button, 4, 2);
    expect(raw.x).toBe(0);
    expect(guides.some((g) => g.x === 0 && g.w === 0)).toBe(true);
  });
  it('never leaves elements on top of each other, whatever people drag', () => {
    let seed = 7;
    const random = (n: number) => (seed = (seed * 48271) % 2147483647) % n;
    const edges: Edge[] = ['n', 'e', 's', 'w', 'ne', 'nw', 'se', 'sw'];
    let list = start;
    for (let i = 0; i < 1500; i++) {
      const id = random(shapes.length);
      const [dx, dy] = [random(900) - 450, random(500) - 250];
      list = (
        shapes[id] === 'fill' && random(2)
          ? plain.resize(list, id, edges[random(8)], dx, dy)
          : random(3)
            ? plain.drag(list, id, dx, dy)
            : plain.resize(list, id, random(2) ? 'e' : 'w', dx, 0)
      ).list;
      expect(clashes(list), 'step ' + i).toEqual([]);
      for (const r of list) {
        expect(r.x).toBeGreaterThanOrEqual(0);
        expect(r.x + r.w).toBeLessThanOrEqual(752.5);
        expect(r.y).toBeGreaterThanOrEqual(0);
      }
      if (bottom(list) > 5000) list = plain.pack(list);
    }
  });
  it('tidies up and changes the usual space', () => {
    const spread = start.map((r, i) => (i === button ? { ...r, y: 600 } : r));
    expect(plain.pack(spread)[button].y).toBe(143 + 16 + 79 + 16);
    const wider = arranger({ ...rules, gap: 24 }).pack(start, 16);
    expect(wider[second].y).toBe(324);
    expect(wider[text].y).toBe(204);
  });
});

it('reads bands from top to bottom, columns from left to right, and badges with their picture', () => {
  expect(reading(start)).toEqual([heading, text, button, picture, badge, second, caption]);
});
it('writes grid lines that only grow under words', () => {
  const { row: vars, parts, on } = styles({ Desktop: store(start, 752) }, shapes);
  expect(on[badge]).toBe(picture);
  expect(vars).toContain('--dc:minmax(0,');
  expect(vars).not.toContain('--tc:');
  const lines = vars.match(/--dr:(.*)/)![1].split(' ');
  expect(lines.filter((t) => t.endsWith(',auto)')).length).toBe(4);
  expect(parts[badge]).toMatch(/--dx:-[\d.]+%;--dy:[\d.]+%/);
  expect(parts[picture]).toContain('--dh:5000/3989');
});

function site() {
  const s = starter();
  const p = s.pages[0];
  p.grids.splice(1, 0, freeRow());
  const cell = () => cells(p.grids)[1][0];
  for (const kind of ['Heading', 'Image', 'Badge'] as const) place(p, section(kind), cell());
  return { s, p, free: p.grids[1].free!, cell };
}
describe('the document', () => {
  it('is saved as version 14, only when a row is freeform', () => {
    const { s, p } = site();
    const before = structuredClone(s);
    p.grids[1].free!.Desktop[0].x = 500;
    expect(parseSite(starter()).version).toBeLessThan(14);
    const saved = editableSite(s);
    expect(saved.version).toBe(14);
    expect(parseSite(JSON.parse(JSON.stringify(saved)))).toEqual(saved);
    expect(summary(before, s)).toContain('Change layout on Home');
  });
  it('keeps a place for every element on every screen', () => {
    const { s, p, free, cell } = site();
    free.Phone = free.Desktop.map(({ x, y, w, h }) => ({ x, y, w, h }));
    const first = structuredClone(free.Desktop);
    place(p, section('Button'), cell(), 2);
    expect(free.Desktop).toHaveLength(4);
    expect(free.Phone).toHaveLength(4);
    expect(free.Desktop[2]).toEqual(first[1]);
    remove(p, 1);
    expect(free.Desktop).toHaveLength(3);
    parseSite(s);
  });
  it('changes the order without moving anything', () => {
    const { s, p, free } = site();
    const [a, b, c] = free.Desktop;
    expect(move(p, 1, 2)).toBe(2);
    expect(free.Desktop).toEqual([b, a, c]);
    expect(free.own).toBe(true);
    expect(p.blocks.map((x) => x.kind).slice(0, 4)).toEqual(['Hero', 'Image', 'Heading', 'Badge']);
    parseSite(s);
  });
  it('moves elements in and out of the row', () => {
    const { s, p, free } = site();
    expect(move(p, 0, 1)).toBe(0);
    expect(p.grids.map((g) => g.counts[0])).toEqual([0, 4, 1, 1]);
    expect(free.Desktop).toHaveLength(4);
    expect(p.blocks[0].kind).toBe('Hero');
    expect(move(p, 3, 4)).toBe(3);
    expect(p.grids.map((g) => g.counts[0])).toEqual([0, 3, 2, 1]);
    expect(p.blocks[3].kind).toBe('Badge');
    parseSite(s);
  });
  it('refuses columns inside the row and places outside it', () => {
    const { s, p, free, cell } = site();
    expect(() => nest(p.grids, cell(), [6, 6])).toThrow(/new row/);
    expect(() => resize(p.grids[1], [6, 6])).toThrow();
    free.Desktop[0].x = unit;
    expect(() => parseSite(s)).toThrow(/Invalid place/);
    free.Desktop[0].x = 0;
    free.Desktop.pop();
    expect(() => parseSite(s)).toThrow(/needs a place/);
    p.grids[1] = { ...row([6, 6], 3), free };
    expect(() => parseSite(s)).toThrow(/Invalid freeform/);
  });
});
