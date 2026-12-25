import { createHash } from 'node:crypto';
import { ownClass, ownRules } from '../src/lib/website/own';
/**
 * The CSS file of one page. The website's whole sheet is made once, with the build. A page takes only the
 * rules for classes in its HTML, in the same order, so it looks exactly as it would with all of them. The
 * owner's own values (src/lib/website/own.ts) come last.
 */
const decode = (s) =>
  s
    .replaceAll('&quot;', '"')
    .replaceAll('&#34;', '"')
    .replaceAll('&#39;', "'")
    .replaceAll('&lt;', '<')
    .replaceAll('&gt;', '>')
    .replaceAll('&amp;', '&');
export function classesIn(html) {
  const names = new Set();
  for (const [, value] of html.matchAll(/\sclass="([^"]*)"/g))
    for (const name of decode(value).split(/\s+/)) if (name) names.add(name);
  return names;
}
/** The index after the end of a string or an escaped character that starts at `i`, or `i` when none does. */
function past(css, i) {
  if (css[i] === '\\') return i + 2;
  if (css[i] !== '"' && css[i] !== "'") return i;
  let end = i + 1;
  while (end < css.length && css[end] !== css[i]) end += css[end] === '\\' ? 2 : 1;
  return end + 1;
}
/** Splits a sheet without comments into statements: `{ head, body }` for a block, `{ head }` for a line. */
function statements(css) {
  const list = [];
  let start = 0;
  let open = -1;
  let depth = 0;
  for (let i = 0; i < css.length; ) {
    const next = past(css, i);
    if (next > i) {
      i = next;
      continue;
    }
    if (css[i] === '{' && !depth++) open = i;
    else if (css[i] === '}' && !--depth) {
      list.push({ head: css.slice(start, open).trim(), body: css.slice(open + 1, i) });
      start = i + 1;
    } else if (css[i] === ';' && !depth) {
      list.push({ head: css.slice(start, i).trim() });
      start = i + 1;
    }
    i++;
  }
  if (depth || css.slice(start).trim()) throw Error('The website sheet is not complete.');
  return list;
}
function selectors(head) {
  const list = [];
  let start = 0;
  let depth = 0;
  for (let i = 0; i < head.length; ) {
    const next = past(head, i);
    if (next > i) {
      i = next;
      continue;
    }
    if ('(['.includes(head[i])) depth++;
    else if (')]'.includes(head[i])) depth--;
    else if (head[i] === ',' && !depth) {
      list.push(head.slice(start, i));
      start = i + 1;
    }
    i++;
  }
  return [...list, head.slice(start)];
}
/** The first class of the website in a selector: the one that an element must have. */
function needs(selector) {
  const [, name] = /\.(site\\:(?:\\[0-9a-f]{1,6}\s?|\\.|[\w-]|\P{ASCII})*)/iu.exec(selector) ?? [];
  return name?.replace(/\\(?:([0-9a-f]{1,6})\s?|(.))/gi, (_, code, char) =>
    code ? String.fromCodePoint(parseInt(code, 16)) : char
  );
}
function read(css) {
  return statements(css).map(({ head, body }) => {
    if (body === undefined) return { text: head + ';' };
    // Start values that Tailwind needs, for browsers that cannot register a variable.
    if (head === '@layer properties') return { initial: head + '{' + body + '}' };
    if (/^@(media|supports|container|layer)\b/.test(head)) return { head, inside: read(body) };
    if (head.startsWith('@')) return { text: head + '{' + body + '}', variable: /^@property\s+(\S+)/.exec(head)?.[1] };
    return { body, choices: selectors(head).map((selector) => ({ selector, needs: needs(selector) })) };
  });
}
function write(tree, used) {
  return tree
    .map((rule) => {
      if (rule.text || rule.initial) return rule.text ?? '';
      if (rule.inside) {
        const inside = write(rule.inside, used);
        return inside && rule.head + '{' + inside + '}';
      }
      const kept = rule.choices.filter((c) => !c.needs || used.has(c.needs)).map((c) => c.selector);
      return kept.length ? kept.join(',') + '{' + rule.body + '}' : '';
    })
    .join('');
}
/** Every class of the website that a sheet has a rule for. */
function names(tree) {
  return tree.flatMap((r) => (r.inside ? names(r.inside) : (r.choices ?? []).flatMap((c) => c.needs ?? [])));
}
/**
 * The styles of a theme, only for what the theme draws. Every selector starts below an element with the class
 * `name`, without more weight, and rules for the whole page become rules for that element.
 */
export function within(css, name) {
  const inside = ':where(.' + name + ')';
  // The element itself, and not one inside it that has a class with the same name.
  const itself = ':where(.' + name + ':not(.' + name + ' *))';
  const place = (list) =>
    list
      .map(({ head, body }) => {
        if (body === undefined) return head + ';';
        if (/^@(media|supports|container|layer)\b/.test(head)) return head + '{' + place(statements(body)) + '}';
        if (head.startsWith('@')) return head + '{' + body + '}';
        const below = selectors(head).map((s) => {
          const rest = s.trim().replace(/^(?:(?::root|:host|html|body)(?![\w-])\s*)+/, '');
          return rest ? inside + ' ' + rest : itself;
        });
        return below.join(',') + '{' + body + '}';
      })
      .join('');
  return place(statements(css.replace(/\/\*[^]*?\*\//g, '')));
}
export const link = '<link rel="stylesheet" href="/site.css">';
/**
 * `whole` is the website sheet. `later` is the source of the components that visitors can change on the
 * page, such as tabs and lists, because their other classes are not in the HTML yet.
 */
export function stylist(whole, later) {
  const tree = read(whole.replace(/\/\*[^]*?\*\//g, ''));
  const waiting = [...new Set(names(tree))].filter((name) => later.includes(name));
  /**
   * Puts the address of its CSS file into a finished page. `start` comes before the rules of the website.
   * `more` holds the owner's own styles for elements, `rules` finds the owner's values by class.
   */
  return function dress(html, start = '', changes = false, more = '', rules = ownRules) {
    const used = classesIn(html);
    const own = [...used].filter((name) => ownClass.test(name));
    if (changes) for (const name of waiting) used.add(name);
    const rest = write(tree.filter((r) => !r.variable), used);
    const read = new Set(rest.match(/--tw-[\w-]+/g));
    const variables = tree.filter((r) => read.has(r.variable)).map((r) => r.text);
    const initial = tree
      .map((r) => r.initial?.replace(/(--tw-[\w-]+):[^;}]*;?/g, (line, name) => (read.has(name) ? line : '')) ?? '')
      .join('');
    const css = start + initial + rest + variables.join('') + rules(own) + more;
    // The name starts like the script's, so every host caches it.
    const name = 'site-' + createHash('sha256').update(css).digest('hex').slice(0, 16) + '.css';
    return { html: html.replace(link, link.replace('site.css', name)), name, css };
  };
}
