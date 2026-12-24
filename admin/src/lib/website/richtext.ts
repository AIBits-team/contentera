/**
 * Formatted text from the CMS as safe HTML, without a DOM, so the website service can use it too.
 * Nothing is passed through: the result is written again from a short list of tags and escaped words.
 */
/** Writing Studio marks the texts that it formatted. Everything else is plain text. */
const marker = '<!--contentera:studio-v1-->';
export const isRich = (value: unknown): value is string => typeof value === 'string' && value.startsWith(marker);

export type Shot = { src: string; srcset?: string };
const allowed = new Set(
  'p h2 h3 blockquote strong em s u code pre br hr a ul ol li figure figcaption img table thead tbody tr td th'.split(' ')
);
const single = new Set(['br', 'hr', 'img']);
/** What stands inside these is not text. */
const silent = /<(script|style|template|noscript|iframe|svg|math|textarea|title|xmp)\b[^]*?(?:<\/\1\s*>|$)/gi;
const token = /<!--[^]*?(?:-->|$)|<(\/?)([a-z][a-z0-9]*)((?:[^>"']|"[^"]*"|'[^']*')*)>|([^<]+|<)/gi;
const picture = /^data:image\/(?:webp|png|jpeg);base64,[a-zA-Z0-9+/]+=*$/;

const named: Record<string, string> = { amp: '&', lt: '<', gt: '>', quot: '"', apos: "'", nbsp: '\u00a0' };
function decode(text: string) {
  return text.replace(/&(?:#(\d{1,7})|#x([\da-f]{1,6})|([a-z]+));/gi, (whole, number, hex, name) => {
    if (name) return named[name.toLowerCase()] ?? whole;
    const code = number ? Number(number) : parseInt(hex, 16);
    return code > 0 && code <= 0x10ffff ? String.fromCodePoint(code) : '';
  });
}
const escape = (text: string) =>
  text.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;').replaceAll('"', '&quot;');
function attributes(source: string) {
  const found: Record<string, string> = {};
  for (const [, name, a, b, c] of source.matchAll(/([a-z-]+)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'>]+)))?/gi))
    found[name.toLowerCase()] ??= decode(a ?? b ?? c ?? '');
  return found;
}
/** The pictures inside a formatted text, the cover first. */
export function picturesIn(value: string) {
  const shots: { src: string; alt: string; cover: boolean }[] = [];
  let cover = false;
  for (const [, close, tag, rest] of value.replace(silent, '').matchAll(token)) {
    const name = tag?.toLowerCase();
    if (name === 'figure') cover = !close && 'data-cover' in attributes(rest);
    if (name !== 'img') continue;
    const { src = '', alt = '' } = attributes(rest);
    if (picture.test(src)) shots.push({ src, alt, cover });
  }
  return shots;
}
/** `shot` says where a picture is on the website. The cover is left out, because the page shows it elsewhere. */
export function richHtml(value: string, shot: (src: string) => Shot | undefined = (src) => ({ src })) {
  const source = value
    .replace(marker, '')
    .replace(silent, '')
    .replace(/<figure\b[^>]*\bdata-cover\b[^>]*>[^]*?<\/figure\s*>/gi, '');
  const open: string[] = [];
  let out = '';
  for (const [, close, tag, rest, text] of source.matchAll(token)) {
    if (text !== undefined) {
      out += escape(decode(text));
      continue;
    }
    const name = tag?.toLowerCase();
    if (!name || !allowed.has(name)) continue;
    if (close) {
      const at = open.lastIndexOf(name);
      if (at >= 0) out += open.splice(at).reverse().map((t) => '</' + t + '>').join('');
      continue;
    }
    const a = attributes(rest);
    let more = '';
    if (name === 'a' && /^https?:\/\//i.test(a.href ?? '')) more = ' href="' + escape(a.href) + '" rel="noopener noreferrer"';
    if (name === 'img') {
      const file = picture.test(a.src ?? '') ? shot(a.src) : undefined;
      if (!file) continue;
      more =
        ' src="' + escape(file.src) + '"' +
        (file.srcset ? ' srcset="' + escape(file.srcset) + '" sizes="(max-width:700px) 100vw, 700px"' : '') +
        ' alt="' + escape(a.alt ?? '') + '" loading="lazy" decoding="async"';
    }
    for (const key of ['colspan', 'rowspan', 'start'])
      if (['td', 'th', 'ol'].includes(name) && /^\d{1,3}$/.test(a[key] ?? '')) more += ' ' + key + '="' + a[key] + '"';
    out += '<' + name + more + '>';
    if (!single.has(name)) open.push(name);
  }
  return out + open.reverse().map((t) => '</' + t + '>').join('');
}
/** The words of a formatted text on one line. */
export const plainWords = (value: string) =>
  decode(
    value
      .replace(silent, '')
      .replace(/<!--[^]*?-->/g, '')
      .replace(/<figcaption\b[^]*?<\/figcaption>/gi, '')
      .replace(/<[^>]*>/g, ' ')
  )
    .replace(/\s+/g, ' ')
    .trim();
