/** Turns the Tailwind classes and the stylesheet of an element into CSS. Studio loads this only when it is needed. */
import { compile } from 'tailwindcss';
import theme from 'tailwindcss/theme.css?raw';
import utilities from 'tailwindcss/utilities.css?raw';
import type { ElementCode } from './element';

/** Tailwind's own theme and the colors, fonts and corners of the website, written into the rules that use them. */
const start =
  '@layer theme, base, components, utilities;' +
  theme.replace('@theme default {', '@theme default inline {') +
  '@theme inline{--color-accent:var(--accent);--color-brand:var(--brand);--color-on-brand:var(--onbrand);--color-paper:var(--paper);--color-ink:var(--ink-base);--color-muted:var(--muted);--font-display:var(--display);--font-body:var(--body);--radius-theme:var(--round)}';

const names = (classes = '') => classes.split(/\s+/).filter(Boolean);
/** Browsers read keyframes only outside of other rules. */
function split(css: string) {
  let inside = '',
    outside = '',
    from = 0;
  for (const found of css.matchAll(/@(?:-webkit-)?keyframes\b/gi)) {
    if (found.index < from) continue;
    let depth = 0,
      end = css.indexOf('{', found.index);
    for (; end >= 0 && end < css.length; end++) {
      if (css[end] === '{') depth++;
      else if (css[end] === '}' && !--depth) break;
    }
    if (end < 0) break;
    inside += css.slice(from, found.index);
    outside += css.slice(found.index, end + 1) + '\n';
    from = end + 1;
  }
  return [inside + css.slice(from), outside];
}
export type Styled = { css: string; /** Classes that Tailwind does not know. They change nothing. */ unknown: string[] };
export type Styles = Pick<ElementCode, 'tailwind' | 'css'>;
/** The styles of some elements, by their class. A class counts twice, so they win over the website's own look. */
export async function elementCss(elements: Iterable<[name: string, Styles]>): Promise<Styled> {
  const list = [...elements].map(([name, { tailwind, css }]) => ({ name, classes: names(tailwind), css: css ?? '' }));
  const unknown: string[] = [];
  for (;;) {
    const text = list.map(({ name, classes, css }) => {
      const [inside, outside] = split(css);
      return '.' + name + '.' + name + '{' + (classes.length ? '@apply ' + classes.join(' ') + ';' : '') + '\n' + inside + '}\n' + outside;
    });
    try {
      return { css: (await compile(start + text.join(''))).build([]), unknown };
    } catch (e) {
      const [, name] = /utility class `([^`]+)`/.exec((e as Error).message) ?? [];
      const owner = name && list.find((l) => l.classes.includes(name) || l.css.includes(name));
      if (!owner) throw e;
      unknown.push(name);
      owner.classes = owner.classes.filter((c) => c !== name);
      owner.css = owner.css.replace(/@apply[^;}]*/g, (rule) => rule.split(/\s+/).filter((c) => c !== name).join(' ').replace(/^@apply\s*$/, ''));
    }
  }
}
/** The CSS file of a Code widget: the Tailwind classes in its HTML and scripts, then its own stylesheet. */
export async function boxCss({ html = '', js = '', css = '' }: ElementCode, website = ''): Promise<string> {
  const used = (html + ' ' + js).split(/[\s"'`<>=;{}]+/).filter((c) => c && c.length < 200 && !/url\(/i.test(c));
  const base = '*,::before,::after{box-sizing:border-box}body{margin:0;font:16px/1.5 system-ui,sans-serif}' + website;
  const { build } = await compile(start + '@layer base{' + base + '}@layer utilities{' + utilities + '}' + css);
  return build([...new Set(used)]);
}
