/**
 * The owner's own values, such as a color or a width, as a class instead of a style attribute. The same
 * values always give the same class, on the server and in the browser. A published page gets the rules in
 * its CSS file (render/sheet.mjs). In Studio they go into a style sheet of the document.
 */
const rules = new Map<string, string>();
/** Enough for many pages at once. Every render puts its rules at the end again, so only old ones go. */
const most = 50000;
export const ownClass = /^e-[0-9a-z]+$/;

/** 53 bits of the text (cyrb53). Browsers offer SHA-256 only as a promise. */
export function digest(text: string) {
  let a = 0xdeadbeef,
    b = 0x41c6ce57;
  for (let i = 0; i < text.length; i++) {
    const c = text.charCodeAt(i);
    a = Math.imul(a ^ c, 2654435761);
    b = Math.imul(b ^ c, 1597334677);
  }
  a = Math.imul(a ^ (a >>> 16), 2246822507) ^ Math.imul(b ^ (b >>> 13), 3266489909);
  b = Math.imul(b ^ (b >>> 16), 2246822507) ^ Math.imul(a ^ (a >>> 13), 3266489909);
  return (4294967296 * (2097151 & b) + (a >>> 0)).toString(36);
}
/** A declaration must not end its rule or change the ones after it. */
function safe(line: string) {
  return !/[{}<>\\@;\n\r]|\/\*|\*\//.test(line) && line.split("'").length % 2 === 1 && line.split('"').length % 2 === 1;
}

let sheet: CSSStyleSheet | undefined;
let known: Set<string> | undefined;
function show(name: string, css: string) {
  // The rules of a published page are in its file already.
  known ??= new Set(document.documentElement.innerHTML.match(/\be-[0-9a-z]+/g));
  if (known.has(name)) return;
  known.add(name);
  if (!sheet) {
    sheet = new CSSStyleSheet();
    document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];
  }
  sheet.insertRule('.' + name + '{' + css + '}', sheet.cssRules.length);
}

type Value = string | number | undefined;
/** `text` holds declarations such as `color:red;margin:0`. Values without content are left out. */
export function own(text?: string | Record<string, Value>, values?: Record<string, Value>): string | undefined {
  if (typeof text === 'object') return own(undefined, text);
  const lines = (text ?? '').split(';').map((s) => s.trim());
  for (const [name, value] of Object.entries(values ?? {}))
    if (value !== undefined && value !== '') lines.push(name + ':' + value);
  const css = lines.filter((line) => line && safe(line)).join(';');
  if (!css) return;
  const name = 'e-' + digest(css);
  if (typeof document === 'undefined') {
    rules.delete(name);
    rules.set(name, css);
    if (rules.size > most) rules.delete(rules.keys().next().value!);
  } else if ('adoptedStyleSheets' in document) show(name, css);
  return name;
}
/** The values behind classes. Another process that calls `own` with each of them gets the same classes. */
export const valuesOf = (names: Iterable<string>) => [...names].flatMap((name) => rules.get(name) ?? []);
const pair = /light-dark\(([^(),]+),[^()]*\)/g;
/** One rule. Browsers without `light-dark()` get the light version. */
export function rule(selector: string, css: string) {
  const light = css.replace(pair, '$1');
  return selector + '{' + light + '}' + (light === css ? '' : '@supports (color:light-dark(red,red)){' + selector + '{' + css + '}}');
}
/** The rules of the classes that a rendered page uses. */
export function ownRules(names: Iterable<string>) {
  return [...names].flatMap((name) => (rules.has(name) ? [rule('.' + name, rules.get(name)!)] : [])).join('');
}
