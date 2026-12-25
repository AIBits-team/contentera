import { expect, it } from 'vitest';
import type { ModelAdapter } from '../agent/runner';
import { careful, colorName, colorsIn, plainLooks, suggestLooks, useBrand } from './brand';
import { contrast } from './catalog';
import { starter } from './site';

const signal = new AbortController().signal;
const bases = [{ id: 'field-notes', name: 'Field Notes', description: 'Calm' }];
function says(...answers: string[]) {
  const asked: Parameters<ModelAdapter['complete']>[0][] = [];
  const model = {
    async complete(input: (typeof asked)[0]) {
      asked.push({ ...input, messages: [...input.messages] });
      return { text: answers[asked.length - 1], toolCalls: [] };
    }
  } as unknown as ModelAdapter;
  return { model, asked };
}
const words = (message: unknown) => (message as { text: string }).text;
const pixels = (...parts: [string, number, number?][]) =>
  new Uint8ClampedArray(parts.flatMap(([c, n, alpha = 255]) => Array.from({ length: n }, () => [1, 3, 5].map((i) => parseInt(c.slice(i, i + 2), 16)).concat(alpha)).flat()));
const direction = (more = {}) => ({
  name: 'Harbor', base: 'field-notes', about: 'Calm and open.', colors: { main: '#ff8a00', paper: '#ffffff', text: '#12262b' },
  headings: 'Fraunces', text: 'Inter', corners: 90, spacing: 24, shadow: 0, ...more
});

it('finds the colors of a logo, and leaves its white ground out', () => {
  expect(colorsIn(pixels(['#ffffff', 700], ['#0b5563', 200], ['#0d5765', 20], ['#ff8a00', 80], ['#ff0000', 500, 0], ['#00ff00', 2]))).toEqual(['#0b5563', '#ff8a00']);
  expect(colorsIn(pixels(['#ffffff', 100], ['#000000', 20]))).toHaveLength(1);
  expect(colorsIn(pixels(['#000000', 10, 0]))).toEqual([]);
});
it('names colors as people do', () => {
  expect(['#0b5563', '#ff8a00', '#ffffff', '#111111', '#808080', '#5c3a1e', '#e0115f', '#1f5fbf'].map(colorName)).toEqual(['teal', 'orange', 'white', 'black', 'gray', 'brown', 'pink', 'blue']);
});
it('makes words readable and says what it changed', () => {
  const { colors, care } = careful({ main: '#ff8a00', paper: '#ffffff', text: '#777777' }, ['#ff8a00']);
  expect(contrast(colors.main, colors.paper)).toBeGreaterThanOrEqual(4.5);
  expect(contrast(colors.text, colors.paper)).toBeGreaterThanOrEqual(7);
  expect(care).toBe('Your orange is too light for words, so buttons and links use a darker one.');
  expect(careful({ main: '#0b5563', paper: '#ffffff', text: '#111111' }, ['#0b5563', '#ff8a00']).care).toBe('Your orange is too light for words, so buttons and links use teal.');
  const dark = careful({ main: '#0b5563', paper: '#101010', text: '#eeeeee' }, []);
  expect(contrast(dark.colors.main, '#101010')).toBeGreaterThanOrEqual(4.5);
});
it('asks AI once more when an answer does not fit, and keeps values in their ranges', async () => {
  const good = JSON.stringify([direction(), direction({ name: 'Ledger', base: 'standard' }), direction({ name: 'Dock', base: 'unknown' })]);
  const { model, asked } = says(JSON.stringify([direction({ headings: 'Comic Sans' }), direction(), direction()]), 'Here:\n```json\n' + good + '\n```');
  const looks = await suggestLooks(['#ff8a00'], 'calm', bases, ['Old'], signal, model);
  expect(looks.map((l) => l.base)).toEqual(['field-notes', '', '']);
  expect(looks[0].about).toBe('Built on Field Notes. Calm and open.');
  expect(looks[0].shapes.corners).toBe(40);
  expect(words(asked[1].messages.at(-1))).toContain('"Comic Sans" does not exist');
  // The picture is not sent, only the colors.
  expect(JSON.parse(words(asked[0].messages[0]))).toEqual({ brand: [{ color: '#ff8a00', name: 'orange' }], feeling: 'calm', alreadySeen: ['Old'], wish: 'Something different' });
  await expect(suggestLooks(['#ff8a00'], '', bases, [], signal, says('no', 'no').model)).rejects.toThrow('AI could not suggest');
});
it('has three different directions without AI', () => {
  const looks = plainLooks(['#ff8a00', '#0b5563'], bases);
  expect(new Set(looks.map((l) => l.name + l.fonts.headings + l.colors.paper)).size).toBe(3);
  for (const { colors } of looks) expect(contrast(colors.main, colors.paper)).toBeGreaterThanOrEqual(4.5);
  expect(plainLooks(['#ff8a00'], [], 1)[0].name).not.toBe(looks[0].name);
  // White and black logos work too.
  expect(plainLooks(['#111111'], [])).toHaveLength(3);
});
it('gives a website the look and keeps its words', () => {
  const site = starter();
  const before = JSON.stringify(site);
  const [look] = plainLooks(['#0b5563'], []);
  const next = useBrand(site, 'Kyoto', look);
  expect(JSON.stringify(site)).toBe(before);
  expect(next.theme!.accent).toBe(look.colors.main);
  expect(next.theme!.radius).toBe(look.shapes.corners);
  // An older website gets a header and a footer, and everything else is as it was.
  next.pages.forEach((p, i) => expect(p.blocks.map((b) => b.heading)).toEqual(expect.arrayContaining(site.pages[i].blocks.map((b) => b.heading))));
});
