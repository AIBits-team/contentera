/** Where the cards of the relationship map go and how the lines between them run. */
export interface Point {
  x: number;
  y: number;
}
export interface Board {
  height: number;
  card: { w: number; h: number };
  me: Point;
  others: Point[];
}

/** Below this width the cards are smaller and zigzag down the board. */
const NARROW = 860;

/** Centres of the new collection's card and of `count` others. */
export function layout(count: number, width: number): Board {
  if (width < NARROW) {
    const step = 172;
    const at = (i: number): Point => ({ x: width * (i % 2 ? 0.72 : 0.28), y: 96 + i * step });
    return {
      height: 192 + count * step,
      card: { w: Math.min(152, width * 0.42), h: 122 },
      me: at(count),
      others: Array.from({ length: count }, (_, i) => at(i))
    };
  }
  const left = Math.floor(count / 2);
  const rows = Math.max(2, count - left);
  const height = Math.max(480, rows * 200 + 40);
  const y = (row: number) => (height * (row + 0.5)) / rows;
  return {
    height,
    card: { w: 220, h: 126 },
    me: { x: width / 2, y: rows > 2 ? height / 2 : height * 0.68 },
    others: Array.from({ length: count }, (_, i) =>
      i < left ? { x: width * 0.14, y: y(i) } : { x: width * 0.86, y: y(i - left) }
    )
  };
}

/** A curve between the facing edges of two cards, and the point its label sits on (`middle`). */
export function connector(a: Point, b: Point, card: Board['card'], width: number, shift = 0): { d: string; middle: Point } {
  const dx = b.x - a.x;
  const dy = b.y - a.y;
  const { w, h } = card;
  let p: [Point, Point, Point, Point];
  if (Math.abs(dx) < 1 && Math.abs(dy) > h * 2.5) {
    // Two cards of one column with others in between: go around them, on the inner side.
    const s = a.x < width / 2 ? 1 : -1;
    const x = a.x + (s * w) / 2;
    const bend = x + s * (120 + shift);
    p = [{ x, y: a.y }, { x: bend, y: a.y }, { x: bend, y: b.y }, { x, y: b.y }];
  } else if (Math.abs(dx) >= Math.abs(dy)) {
    const s = dx >= 0 ? 1 : -1;
    const from = { x: a.x + (s * w) / 2, y: a.y + shift };
    const to = { x: b.x - (s * w) / 2, y: b.y + shift };
    const reach = Math.max(50, Math.abs(to.x - from.x) / 2);
    p = [from, { x: from.x + s * reach, y: from.y }, { x: to.x - s * reach, y: to.y }, to];
  } else {
    const s = dy >= 0 ? 1 : -1;
    const from = { x: a.x + shift, y: a.y + (s * h) / 2 };
    const to = { x: b.x + shift, y: b.y - (s * h) / 2 };
    const reach = Math.max(30, Math.abs(to.y - from.y) / 2);
    p = [from, { x: from.x, y: from.y + s * reach }, { x: to.x, y: to.y - s * reach }, to];
  }
  const at = (k: 'x' | 'y') => (p[0][k] + 3 * p[1][k] + 3 * p[2][k] + p[3][k]) / 8;
  const text = (q: Point) => `${q.x} ${q.y}`;
  return { d: `M${text(p[0])}C${text(p[1])} ${text(p[2])} ${text(p[3])}`, middle: { x: at('x'), y: at('y') } };
}
