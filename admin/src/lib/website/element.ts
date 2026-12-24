/** Code, styles and events that belong to one element of a page. */
import { codeNeeds, lineAt, type Need } from './snippets';
import { digest } from './own';
import { actionsFor } from './buttons';
import type { Block, WebPage } from './site';

export const moments = { click: 'It is clicked', view: 'It scrolls into view', load: 'The page opens' } as const;
export type Moment = keyof typeof moments;
export const whenRuns: Record<Moment, string> = {
  click: 'when it is clicked',
  view: 'when it scrolls into view',
  load: 'when the page opens'
};
export type ElementCode = {
  /** Only in the Code widget. */
  html?: string;
  js?: string;
  /** What starts the JavaScript. The Code widget starts with its box. */
  on?: Moment;
  needs?: Need;
  /** Classes of Tailwind CSS. They become rules in the CSS file of the page. */
  tailwind?: string;
  css?: string;
  /** The height of a Code widget in pixels. Without it, the box fits its content. */
  height?: number;
  /** AI wrote it, at least in part. */
  ai?: true;
  off?: true;
};
/** An event for the connected services. */
export type Signal = { on: Moment; name: string };
export const elementLimits = { html: 20_000, js: 20_000, css: 10_000, tailwind: 2_000, events: 3, height: [80, 2000] } as const;
export const widget = 'Code';

/** The rules that may stand in the stylesheet of an element. Others load files or change the whole website. */
const allowed = ['media', 'container', 'supports', 'keyframes', 'starting-style', 'apply'];
/** What is wrong with a stylesheet, or nothing. */
export function cssFault(css: string): string {
  if (css.length > elementLimits.css) return 'This stylesheet is too long. Use up to 10,000 characters.';
  // Escapes can hide a word such as url.
  const plain = css.replace(/\\([0-9a-f]{1,6})\s?/gi, (_, code) => String.fromCodePoint(Math.min(parseInt(code, 16), 0x10ffff)));
  const on = (at: number) => 'Line ' + lineAt(plain, at) + ': ';
  const open: number[] = [];
  for (let i = 0; i < plain.length; i++) {
    const c = plain[i];
    if (c === '\\') i++;
    else if (plain.startsWith('/*', i)) {
      const end = plain.indexOf('*/', i + 2);
      if (end < 0) return on(i) + 'the comment has no end. Add */ after it.';
      i = end + 1;
    } else if (c === '"' || c === "'") {
      let end = i + 1;
      while (end < plain.length && plain[end] !== c && plain[end] !== '\n') end += plain[end] === '\\' ? 2 : 1;
      if (plain[end] !== c) return on(i) + 'the text has no closing quote.';
      i = end;
    } else if (c === '{') open.push(i);
    else if (c === '}' && open.pop() === undefined) return on(i) + 'there is a } too many.';
  }
  if (open.length) return on(open.at(-1)!) + 'a } is missing after this.';
  const tag = plain.search(/<\/?(?:style|script)|<!--/i);
  if (tag >= 0) return on(tag) + 'write only CSS, without tags.';
  const loads = plain.search(/url\s*\(|image-set\s*\(|\bsrc\s*\(|@import/i);
  if (loads >= 0) return on(loads) + 'a stylesheet cannot load files. Use pictures from your library instead.';
  for (const found of plain.matchAll(/@(-?[a-z][a-z-]*)/gi))
    if (!allowed.includes(found[1].toLowerCase().replace(/^-(?:webkit|moz)-/, '')))
      return on(found.index) + '@' + found[1] + ' does not work for one element.';
  return '';
}
/** What is wrong with the Tailwind classes, or nothing. Tailwind itself says which ones it does not know. */
export function tailwindFault(classes: string): string {
  if (classes.length > elementLimits.tailwind) return 'Use up to 2,000 characters of Tailwind classes.';
  const wrong = classes.split(/\s+/).find((c) => /[{};"\\<]|url\(|image-set\(|^@/i.test(c));
  return wrong ? 'Remove ' + wrong.slice(0, 40) + '. Use only class names, with spaces between them.' : '';
}
/** What would end the script tag around the JavaScript. `syntax.ts` finds the other mistakes. */
export function jsLimit(js: string): string {
  if (js.length > elementLimits.js) return 'This code is too long. Use up to 20,000 characters.';
  const at = js.search(/<\/?script|<!--/i);
  return at < 0 ? '' : 'Line ' + lineAt(js, at) + ': write only JavaScript, without script tags.';
}
export function eventFault(name: string): string {
  if (!/^[a-z][a-z0-9_]{0,39}$/i.test(name)) return 'Start with a letter. Use up to 40 letters, numbers and _.';
  return /^(?:ga|google|firebase)_/i.test(name) ? 'Google keeps names that start with ' + name.split('_')[0] + '_ for itself.' : '';
}
function details(raw: unknown) {
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) throw Error('Invalid code on an element.');
  return raw as Record<string, unknown>;
}
export const isMoment = (v: unknown): v is Moment => typeof v === 'string' && Object.hasOwn(moments, v);
export function parseCode(raw: unknown, kind: string): ElementCode | undefined {
  if (raw === undefined) return;
  const d = details(raw);
  const text = (key: 'html' | 'js' | 'css' | 'tailwind') =>
    typeof d[key] === 'string' ? (d[key] as string).replace(/\r\n?/g, '\n').trim() : '';
  const box = kind === widget;
  const result: ElementCode = {};
  const [html, js, css, tailwind] = [box ? text('html') : '', text('js'), text('css'), box ? '' : text('tailwind')];
  if (html.length > elementLimits.html) throw Error('This HTML is too long. Use up to 20,000 characters.');
  const wrong = (js && jsLimit(js)) || (css && cssFault(css)) || (tailwind && tailwindFault(tailwind));
  if (wrong) throw Error(wrong);
  if (html) result.html = html;
  if (js) result.js = js;
  if (js && !box) {
    if (d.on !== undefined && !isMoment(d.on)) throw Error('Choose when the code of an element starts.');
    result.on = d.on ?? 'click';
  }
  if (box || js) {
    if (d.needs !== undefined && (typeof d.needs !== 'string' || !Object.hasOwn(codeNeeds, d.needs)))
      throw Error('Choose when the code of an element may run.');
    result.needs = (d.needs as Need | undefined) ?? 'marketing';
  }
  if (tailwind) result.tailwind = tailwind.split(/\s+/).join(' ');
  if (css) result.css = css;
  if (box && d.height !== undefined) {
    const [least, most] = elementLimits.height;
    if (typeof d.height !== 'number' || !Number.isInteger(d.height) || d.height < least || d.height > most)
      throw Error('Choose a height from ' + least + ' to ' + most + ' pixels.');
    result.height = d.height;
  }
  if (!box && !js && !css && !tailwind) return;
  if (d.ai === true) result.ai = true;
  if (d.off === true && (js || box)) result.off = true;
  return result;
}
export function parseSignals(raw: unknown): Signal[] | undefined {
  if (raw === undefined) return;
  if (!Array.isArray(raw) || raw.length > elementLimits.events) throw Error('Use up to three events on an element.');
  const list = raw.map((value) => {
    const { on, name } = details(value);
    if (!isMoment(on)) throw Error('Choose when an event starts.');
    const wrong = eventFault(typeof name === 'string' ? name : '');
    if (wrong) throw Error('Name of the event: ' + wrong);
    return { on, name: name as string };
  });
  return list.length ? list : undefined;
}

/** A Code widget with something in it. */
export const isBox = (b: Pick<Block, 'kind' | 'code'>) => b.kind === widget && !!(b.code?.html || b.code?.js) && !b.code.off;
/** JavaScript that runs in the page itself. */
export const runsCode = (b: Pick<Block, 'kind' | 'code'>) => b.kind !== widget && !!b.code?.js && !b.code.off;
/** Scripts find an element by this name. Studio gives every element one, other programs may not. */
export const nodeName = (page: WebPage, i: number) => page.blocks[i].nodeId ?? page.id + '-' + i;
export function elementName(b: Block, page: WebPage) {
  const label = (b.kind === 'Button' ? actionsFor(b, page)[0]?.label : '') || b.heading;
  if (b.kind === widget) return label.slice(0, 60);
  return label && label !== b.kind ? b.kind + ' ' + label.slice(0, 60) : b.kind;
}
/** Styles and code are meant for the button or the picture itself, not for the room around it. */
export const hasPart = (b: Block, page: WebPage) =>
  b.kind === 'Image' || (b.kind === 'Button' && actionsFor(b, page).length === 1);
/** The class that carries the element's own styles. Equal styles share one. */
export function styleClass(b: Pick<Block, 'kind' | 'code'>): string | undefined {
  const { css = '', tailwind = '' } = b.code ?? {};
  return b.kind !== widget && (css || tailwind) ? 'c-' + digest(tailwind + '\n' + css) : undefined;
}
/** Studio sets `show`, so that styles show while people edit. Published pages have them in their CSS file. */
export const canvas: { show?: (name: string, code: ElementCode) => void } = {};
