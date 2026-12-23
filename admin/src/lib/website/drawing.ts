const namespace = 'http://www.w3.org/2000/svg';
const tags = new Set(
  (
    'svg g defs title desc style path rect circle ellipse line polyline polygon text tspan ' +
    'linearGradient radialGradient stop clipPath mask'
  ).split(' ')
);
const entity = /&(?!(?:amp|lt|gt|quot|apos|#\d{1,6}|#x[\da-f]{1,6});)/i;
const outside = /@import|\b(?:image|image-set|src)\s*\(|url\s*\((?!\s*(["']?)#[\w-]+\1\s*\))/i;

/** The first example, so that a new widget moves before anything is pasted. */
export const sample =
  '<svg viewBox="0 0 320 180"><style>.sun{animation:rise 4s ease-in-out infinite alternate}@keyframes rise{from{transform:translateY(24px)}to{transform:none}}</style><rect width="320" height="180" fill="#e8f1ec"/><circle class="sun" cx="160" cy="76" r="30" fill="#e9b44c"/><path d="M0 132q80-48 160 0t160 0v48H0z" fill="#194b40"/></svg>';

function check(ok: unknown, message: string): asserts ok {
  if (!ok) throw Error(message);
}

/** Styles and attributes are matched as written, so escapes that could hide an address are refused. */
function style(value: string) {
  check(
    !/\\|&#/.test(value) && !outside.test(value.replace(/&(?:quot|apos);/g, '"')),
    'Drawings cannot load files. Use only colors, shapes and gradients inside the drawing.'
  );
}

/**
 * Checks a pasted SVG and returns it ready to show as an image. Images are strict XML, never run scripts and
 * never load files; the checks keep that true for any page and explain what to change instead of showing nothing.
 */
export function drawing(source: string) {
  const text = source
    .replace(/^\uFEFF?\s*(?:<\?xml[^<>]*\?>)?/, '')
    .replace(/<!--(?:(?!--)[\s\S])*-->/g, '')
    .trim();
  const open: string[] = [];
  const ids = new Set<string>();
  let end = 0,
    root = '';
  for (const match of text.matchAll(/<(\/?)([a-zA-Z]+)((?:\s+[\w:-]+\s*=\s*(?:"[^"<]*"|'[^'<]*'))*)\s*(\/?)>/g)) {
    const [whole, closing, tag, attributes, empty] = match;
    const between = text.slice(end, match.index);
    check(!/[<]|\]\]>/.test(between) && !entity.test(between), 'Paste a complete SVG drawing.');
    if (open.at(-1) === 'style') style(between);
    check(open.length || !between, 'Paste one SVG drawing, without other text.');
    end = match.index + whole.length;
    check(tags.has(tag), 'Remove <' + tag + '>. Drawings hold shapes, text, gradients and a style tag.');
    if (closing) {
      check(!attributes && !empty && open.pop() === tag, 'Close every tag in the drawing.');
      continue;
    }
    check(open.length ? open.at(-1) !== 'style' : tag === 'svg' && !root, 'Paste one SVG drawing.');
    const names = new Set<string>();
    for (const [, name, quoted] of attributes.matchAll(/([\w:-]+)\s*=\s*("[^"]*"|'[^']*')/g)) {
      const value = quoted.slice(1, -1);
      check(!names.has(name) && !entity.test(value), 'Check the ' + name + ' setting of <' + tag + '>.');
      names.add(name);
      if (name === 'xmlns') check(value === namespace, 'Paste an SVG drawing.');
      else if (name !== 'xmlns:xlink' && name !== 'xml:space') {
        check(
          /^[a-z][\w-]*$/i.test(name) && !/^(?:on|href$|src$)/i.test(name),
          'Remove ' + name + ' from <' + tag + '>. Drawings cannot hold scripts or links.'
        );
        style(value);
      }
      if (name === 'id') ids.add(value);
    }
    if (!root) {
      const box = /\sviewBox\s*=\s*["']\s*([^"']+?)\s*["']/.exec(attributes)?.[1].split(/[\s,]+/).map(Number);
      check(
        box?.length === 4 && box.every(Number.isFinite) && box[2] > 0 && box[3] > 0,
        'Add a viewBox to the svg tag, such as viewBox="0 0 320 180".'
      );
      check(!empty, 'Paste a complete SVG drawing.');
      root = '<svg' + (names.has('xmlns') ? '' : ' xmlns="' + namespace + '"') + attributes + '>';
    }
    if (!empty) open.push(tag);
  }
  check(root && !open.length && end === text.length, 'Paste a complete SVG drawing.');
  for (const [, id] of text.matchAll(/url\s*\(\s*(?:["']|&quot;|&apos;)?#([\w-]+)/gi))
    check(ids.has(id), 'This drawing uses #' + id + ', which is not in it. Paste that part too.');
  return (
    root +
    text.slice(text.indexOf('>') + 1, text.lastIndexOf('</')) +
    '<style>@media(prefers-reduced-motion:reduce){*{animation:none!important;transition:none!important}}</style></svg>'
  );
}

/** Kept apart from the page as an image, so class names and gradients never mix with the website's own. */
export function drawingSources(source: string) {
  const moving = drawing(source);
  // Browsers do not tell an image about the visitor's motion setting, so the page picks between two images.
  const still = moving.replace(
    /\(\s*prefers-reduced-motion\s*(?::\s*(reduce|no-preference)\s*)?\)/gi,
    (_, setting?: string) => (setting?.toLowerCase() === 'no-preference' ? '(max-width:0)' : '(min-width:0)')
  );
  const address = (svg: string) => 'data:image/svg+xml,' + encodeURIComponent(svg);
  return { moving: address(moving), still: address(still) };
}
