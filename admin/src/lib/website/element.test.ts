import { expect, it } from 'vitest';
import { cssFault, eventFault, parseCode, parseSignals, styleClass, tailwindFault } from './element';
import { boxCss, elementCss } from './styling';
import { jsFault } from './syntax';
import { codes, signals, uses, withoutOutside } from './connections';
import { parseSite, section, starter } from './site';

const page = (blocks: Record<string, unknown>[]) => {
  const site = starter();
  const [home] = site.pages;
  return parseSite({ ...site, pages: [{ ...home, grids: blocks.map(() => ({ spans: [12], counts: [1], gap: 16 })), blocks, links: [] }] });
};

it('reads code, styles and events, and refuses what would break the page', () => {
  expect(parseCode({ js: ' a()\r\n', on: 'view', needs: 'necessary', tailwind: ' p-4  flex ', css: 'color:red' }, 'Button')).toEqual({
    js: 'a()', on: 'view', needs: 'necessary', tailwind: 'p-4 flex', css: 'color:red'
  });
  // Without a choice, code asks first.
  expect(parseCode({ js: 'a()' }, 'Button')).toEqual({ js: 'a()', on: 'click', needs: 'marketing' });
  expect(parseCode({ html: '<p>x</p>', height: 300 }, 'Code')).toEqual({ html: '<p>x</p>', needs: 'marketing', height: 300 });
  expect(parseCode({ html: '<p>x</p>' }, 'Button')).toBeUndefined();
  expect(() => parseCode({ html: 'x', height: 5 }, 'Code')).toThrow('Choose a height from 80 to 2000 pixels.');
  expect(() => parseCode({ js: 'a()\n"</script>"' }, 'Button')).toThrow('Line 2: write only JavaScript');
  expect(() => parseCode({ js: 'a()', on: 'hover' }, 'Button')).toThrow('Choose when');
  expect(() => parseCode({ js: 'a()', on: 'constructor' }, 'Button')).toThrow('Choose when');
  expect(parseSignals([{ on: 'click', name: 'book_now' }])).toEqual([{ on: 'click', name: 'book_now' }]);
  expect(() => parseSignals([{ on: 'click', name: 'book now' }])).toThrow('letters, numbers');
  expect(eventFault('ga_x')).toContain('Google keeps');
});
it('allows a stylesheet only for its element', () => {
  for (const good of ['color: red;', '&:hover { color: red }', '@media (width < 40rem) { padding: 0 }', 'content: "}"; /* { */', '@keyframes a { to { opacity: 0 } }'])
    expect(cssFault(good)).toBe('');
  expect(cssFault('color:red;\n} body { display:none')).toBe('Line 2: there is a } too many.');
  expect(cssFault('&:hover {\ncolor: red')).toBe('Line 1: a } is missing after this.');
  expect(cssFault('/* x')).toContain('no end');
  expect(cssFault('content: "x')).toContain('closing quote');
  for (const bad of ['background: url(x)', 'background: u\\72l(x)', '@import "x";', '@font-face { src : a }', '</style>', '@layer base { a { b: c } }', '@plugin "x";', '@source "../";'])
    expect(cssFault(bad), bad).not.toBe('');
  expect(tailwindFault('p-4 hover:bg-[#fff] data-[x=y]:flex')).toBe('');
  for (const bad of ['p-4;} body{', 'bg-[url(x)]', '@apply']) expect(tailwindFault(bad), bad).not.toBe('');
});
it('finds mistakes in JavaScript with their line', () => {
  expect(jsFault('const r = await fetch("/a");\nif (!r.ok) return;\nelement.remove()')).toBe('');
  expect(jsFault('a();\nb(;')).toMatch(/^Line 2: /);
  expect(jsFault('}; alert(1); {')).toMatch(/^Line 1: /);
  expect(jsFault('let element = 1', true)).toBe('');
});
it('turns Tailwind classes and own CSS into finished rules', async () => {
  const { css, unknown } = await elementCss([
    ['c-1', { tailwind: 'p-4 nonsense hover:bg-brand rounded-theme md:flex', css: 'letter-spacing: 1px;\n&:hover { opacity: .5 }\nanimation: a 1s;\n@keyframes a { to { opacity: 0 } }' }],
    ['c-2', { css: 'color: red; @apply underline;' }]
  ]);
  expect(unknown).toEqual(['nonsense']);
  expect(css).toMatch(/\.c-1\.c-1 ?\{/);
  expect(css).toContain('var(--brand)');
  expect(css).toContain('var(--round)');
  expect(css).not.toContain('@apply');
  expect(css).toMatch(/^@keyframes a/m);
  expect(css).toMatch(/\.c-2\.c-2 ?\{[^}]*underline/);
  const box = await boxCss({ html: '<p class="p-4 text-accent">x</p>', css: 'p { margin: 1px }' }, ':root{--accent:#123456}');
  expect(box).toMatch(/\.p-4/);
  expect(box).toContain('#123456');
  expect(box).toContain('margin: 1px');
});
it('gives elements code of their own, which confirmation, policies and safe mode know', () => {
  const site = page([
    { ...section('Button'), nodeId: 'b1', code: { js: 'a()', needs: 'necessary', css: 'color:red' }, events: [{ on: 'click', name: 'book' }] },
    { ...section('Text'), nodeId: 't1', code: { tailwind: 'p-4' } },
    { ...section('Code'), nodeId: 'w1', code: { html: '<p>x</p>' } },
    { ...section('Code'), nodeId: 'w2', code: { html: '<p>x</p>', off: true } }
  ]);
  expect(site.version).toBe(22);
  expect(codes(site).filter((c) => c.element)).toHaveLength(2);
  expect(signals(site)).toHaveLength(1);
  // A closed box has rules of its own, so the page stays strict.
  expect(uses(site)).toContain('code');
  const [b, t, w] = withoutOutside(site).pages[0].blocks;
  expect(b.code?.js).toBeUndefined();
  expect(b.code?.css).toBe('color:red');
  expect(t.code?.tailwind).toBe('p-4');
  expect(w.code?.html).toBeUndefined();
  expect(uses(page([{ ...section('Code'), nodeId: 'w1', code: { html: '<p>x</p>' } }]))).not.toContain('code');
  expect(styleClass(site.pages[0].blocks[1])).toMatch(/^c-/);
  // Older websites stay without it.
  expect(page([section('Text')]).pages[0].blocks[0].code).toBeUndefined();
});
