/** Code from other providers, for the whole website or for chosen pages. */
import type { Connections, Purpose } from './connections';

export type CodePlace = 'head' | 'start' | 'end';
/** `necessary` runs right away, for every visitor. */
export type Need = 'necessary' | Purpose;
export type Snippet = {
  id: string;
  name: string;
  code: string;
  place: CodePlace;
  needs: Need;
  /** The pages it runs on. Without it, the whole website. An empty list runs nowhere. */
  pages?: string[];
  off?: true;
};
export const codeLimits = { count: 20, name: 60, code: 20_000 };
export const codePlaces: Record<CodePlace, { label: string; note: string }> = {
  head: { label: 'In the head', note: 'Runs before the page shows, so it can slow the page down.' },
  start: { label: 'Start of the page', note: 'Runs just before the first content.' },
  end: { label: 'End of the page', note: 'Runs after the content. Best for most tools.' }
};
export const codeNeeds: Record<Need, { label: string; note: string }> = {
  statistics: {
    label: 'After the visitor accepts statistics',
    note: 'For code that counts visits or records how people use the page.'
  },
  marketing: {
    label: 'After the visitor accepts marketing',
    note: 'For ads, chat tools and anything that follows visitors.'
  },
  necessary: { label: 'Right away, without asking', note: 'It also runs for visitors who refuse.' }
};

type Tag = { name: string; end: boolean; at: number; stop: number };
// These have no end tag.
const single = new Set('area br col embed hr img input link meta param source track wbr'.split(' '));
// A browser reads what is inside these as plain text.
const plain = new Set(['script', 'style', 'textarea', 'iframe']);
const refused = new Set(['html', 'head', 'body', 'base', 'title', 'plaintext', 'frameset', 'frame', 'xmp']);
const inHead = new Set(['script', 'style', 'link', 'meta', 'noscript', 'template']);
export const lineAt = (text: string, at: number) => text.slice(0, at).split('\n').length;

/** Reads the tags of a snippet. Throws with the line of the first mistake that could break the page around it. */
function read(code: string, place: CodePlace): Tag[] {
  const tags: Tag[] = [];
  const open: Tag[] = [];
  const where = (at: number) => ' on line ' + lineAt(code, at);
  function text(from: number, to: number) {
    const loose = code.slice(from, to).search(/\S/);
    if (loose >= 0 && !open.length)
      throw Error(
        'Line ' + lineAt(code, from + loose) + ' is outside the tags, so visitors would read it as text. Put JavaScript between <script> and </script>.'
      );
  }
  let at = 0;
  while (at < code.length) {
    const next = code.slice(at).search(/<[a-z!/?]/i);
    if (next < 0) break;
    text(at, at + next);
    at += next;
    if (code.startsWith('<!--', at)) {
      const end = code.indexOf('-->', at + 4);
      if (end < 0 || /^<!---?>/.test(code.slice(at, at + 6))) throw Error('The comment' + where(at) + ' has no end. Add --> after it.');
      at = end + 3;
      continue;
    }
    const [head, slash, word] = /^<(\/?)([a-z][a-z0-9-]*)/i.exec(code.slice(at, at + 80)) ?? [];
    if (!head) throw Error('Remove the ' + code.slice(at, at + 2) + where(at) + '. It does not belong in a page.');
    const name = word.toLowerCase();
    const rest = /^(?:[^>"']|"[^"]*"|'[^']*')*>/.exec(code.slice(at + head.length));
    if (!rest) throw Error('The ' + name + ' tag' + where(at) + ' is not complete. Check its quotes and the > at its end.');
    if (refused.has(name)) throw Error('Remove the ' + name + ' tag' + where(at) + '. Every page already has its own.');
    const tag = { name, end: !!slash, at, stop: at + head.length + rest[0].length };
    at = tag.stop;
    if (tag.end) {
      if (open.at(-1)?.name !== name) {
        const missing = open.some((t) => t.name === name) ? open.at(-1)! : null;
        if (missing) throw noEnd(missing);
        throw Error('The </' + name + '>' + where(tag.at) + ' has no start.');
      }
      open.pop();
      continue;
    }
    if (place === 'head' && !open.length && !inHead.has(name))
      throw Error('The ' + name + ' tag' + where(tag.at) + ' does not work in the head. Choose the start or end of the page.');
    tags.push(tag);
    if (single.has(name)) continue;
    if (!plain.has(name)) {
      open.push(tag);
      continue;
    }
    const end = code.slice(at).search(new RegExp('</' + name + '[\\s/>]', 'i'));
    if (end < 0) throw noEnd(tag);
    // Inside such a comment the browser skips the first end tag.
    if (name === 'script' && /<!--[^]*<script/i.test(code.slice(at, at + end))) throw Error('Remove the <!-- in the script' + where(tag.at) + '.');
    at += end;
    open.push(tag);
  }
  text(at, code.length);
  if (open.length) throw noEnd(open.at(-1)!);
  return tags;
  function noEnd(tag: Tag) {
    return Error('The ' + tag.name + ' tag' + where(tag.at) + ' has no end. Add </' + tag.name + '> after ' + (tag.name === 'script' ? 'the code.' : 'its content.'));
  }
}
/** What is wrong with the code, or nothing. */
export function codeFault(code: string, place: CodePlace): string {
  if (!code.trim()) return 'Paste the code first.';
  if (code.length > codeLimits.code) return 'This code is too long. Use up to 20,000 characters, or link to a file.';
  if (!/<[a-z!/]/i.test(code)) return 'Put the code between <script> and </script>.';
  try {
    read(code, place);
    return '';
  } catch (e) {
    return (e as Error).message;
  }
}
export function parseSnippets(raw: unknown, pages: Set<string>): Snippet[] | undefined {
  if (raw === undefined) return;
  if (!Array.isArray(raw) || raw.length > codeLimits.count)
    throw Error('Use up to ' + codeLimits.count + ' pieces of custom code.');
  const ids = new Set<string>();
  const list = raw.map((value) => {
    const d = (value && typeof value === 'object' ? value : {}) as Record<string, unknown>;
    const { id, place, needs } = d;
    const name = typeof d.name === 'string' ? d.name.trim() : '';
    const code = typeof d.code === 'string' ? d.code.replace(/\r\n?/g, '\n').trim() : '';
    if (typeof id !== 'string' || !/^[\w-]{1,60}$/.test(id) || ids.has(id)) throw Error('Invalid custom code.');
    ids.add(id);
    if (!name || name.length > codeLimits.name) throw Error('Give the custom code a name of up to ' + codeLimits.name + ' characters.');
    if (typeof place !== 'string' || !Object.hasOwn(codePlaces, place)) throw Error('Choose a place for ' + name + '.');
    if (typeof needs !== 'string' || !Object.hasOwn(codeNeeds, needs)) throw Error('Choose when ' + name + ' loads.');
    const wrong = codeFault(code, place as CodePlace);
    if (wrong) throw Error(name + ': ' + wrong);
    const result: Snippet = { id, name, code, place: place as CodePlace, needs: needs as Need };
    if (d.pages !== undefined) {
      if (!Array.isArray(d.pages)) throw Error('Choose the pages for ' + name + '.');
      // Code for a page that was removed must not spread to the other pages.
      result.pages = [...pages].filter((p) => (d.pages as unknown[]).includes(p));
    }
    if (d.off === true) result.off = true;
    return result;
  });
  return list.length ? list : undefined;
}
/** Writes the snippet and line on every script tag, so that the test page can say where an error is. */
export function marked({ id, code, place }: Snippet) {
  for (const tag of read(code, place).reverse()) {
    if (tag.name !== 'script') continue;
    const at = tag.stop - (code[tag.stop - 2] === '/' ? 2 : 1);
    code = code.slice(0, at) + ' data-code="' + id + ':' + lineAt(code, at) + '"' + code.slice(at);
  }
  return code;
}
/** A ready connection that does the same as this code, unless another ID is already connected. */
export function readyService(code: string, connections: Connections = {}) {
  const found = (
    [
      ['gtm', /googletagmanager\.com\/(?:gtm\.js|ns\.html)[^]*?\b(GTM-[A-Z0-9]{4,10})\b/],
      ['ga', /googletagmanager\.com\/gtag\/js\?id=(G-[A-Z0-9]{6,12})\b/],
      ['meta', /connect\.facebook\.net[^]*?fbq\(\s*['"]init['"]\s*,\s*['"](\d{10,20})['"]/],
      ['tiktok', /analytics\.tiktok\.com[^]*?ttq\.load\(\s*['"]([A-Z0-9]{15,30})['"]/]
    ] as const
  ).flatMap(([id, pattern]) => {
    const value = pattern.exec(code)?.[1];
    return value ? [{ id, code: value }] : [];
  })[0];
  return found && (connections[found.id] ?? found.code) === found.code ? found : null;
}
/** The lines of two versions, with what was taken out and added. */
export function compareCode(before: string, after: string) {
  const a = before.split('\n'),
    b = after.split('\n');
  const same = Array.from({ length: a.length + 1 }, () => new Uint16Array(b.length + 1));
  for (let i = a.length - 1; i >= 0; i--)
    for (let j = b.length - 1; j >= 0; j--)
      same[i][j] = a[i] === b[j] ? same[i + 1][j + 1] + 1 : Math.max(same[i + 1][j], same[i][j + 1]);
  const lines: { text: string; change: '' | 'removed' | 'added' }[] = [];
  let i = 0,
    j = 0;
  while (i < a.length || j < b.length)
    if (i < a.length && j < b.length && a[i] === b[j]) {
      lines.push({ text: a[i++], change: '' });
      j++;
    } else if (i < a.length && (j === b.length || same[i + 1][j] >= same[i][j + 1])) lines.push({ text: a[i++], change: 'removed' });
    else lines.push({ text: b[j++], change: 'added' });
  return lines;
}
