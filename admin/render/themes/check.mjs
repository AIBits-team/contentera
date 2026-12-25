/**
 * Checks the HTML that a theme wrote, before it goes into a website. The theme's code could write anything, so
 * this looks at the finished elements and not at the code.
 */
import { createRequire } from 'node:module';
import { parseFragment, serialize } from 'parse5';
import { ThemeError } from './package.mjs';

const resolver = createRequire(createRequire(import.meta.url).resolve('astro/package.json'));
const own = async (name) => (await import(resolver.resolve('@astrojs/runtime/_internal/' + name + '.js')));
/** The short scripts and the style that Astro itself writes for components that run in the browser. */
const starters = new Set();
for (const name of ['server/astro-island', 'client/idle', 'client/load', 'client/media', 'client/only', 'client/visible'])
  starters.add((await own(name + '.prebuilt')).default);
export const islandStyle = (await own('server/astro-island-styles')).ISLAND_STYLES;

/** Elements that load or show other documents, change the page around them, or are read in unusual ways. */
const never = new Set(
  ('applet base embed form frame frameset iframe link math meta noembed noframes noscript object plaintext portal style template xmp').split(' ')
);
const addresses = new Set(['href', 'src', 'srcset', 'poster', 'background', 'data', 'cite', 'longdesc', 'manifest', 'imagesrcset']);
const scriptFile = /^\/(site-[a-f0-9]{16}\.js)$/;
const refuse = (what) => {
  throw new ThemeError('The theme wrote ' + what + ', which is not allowed.');
};
/** The address without the characters that browsers skip. */
const bare = (s) => s.replace(/[\0-\x20]/g, '').replaceAll('\\', '/');
const outside = (s) => /^([a-z][a-z0-9+.-]*:|\/\/)/i.test(s);
function address(tag, name, value) {
  const at = bare(value);
  if (name === 'href' && (tag === 'a' || tag === 'area')) {
    if (outside(at) && !/^(https?:\/\/|mailto:|tel:)/i.test(at)) refuse('a link to "' + at.slice(0, 60) + '"');
  } else if (name === 'href') {
    if (!at.startsWith('#')) refuse('an address in <' + tag + '>');
  } else if (name === 'cite') {
    if (outside(at) && !/^https?:\/\//i.test(at)) refuse('an address in <' + tag + '>');
  } else {
    // A list of pictures has several addresses.
    for (const one of name.endsWith('srcset') && !/^data:/i.test(at) ? value.split(',').map(bare) : [at])
      if (outside(one) && !/^data:image\//i.test(one)) refuse('a file from another address in <' + tag + '>');
  }
}
/**
 * One section as clean HTML, and the scripts that it needs, for the end of the page. `scripts` are the names of
 * all scripts of the theme, and `allow` the ones that a person allowed. The others are left out, and their
 * components show what they show before a visitor uses them.
 */
export function check(html, scripts, allow = []) {
  const read = (text) => parseFragment(text, { scriptingEnabled: false });
  const tree = read(html);
  const found = { all: new Set(scripts), allow: new Set(allow), starters: new Set(), files: new Set(), islands: 0 };
  walk(tree, found);
  const clean = serialize(tree);
  // Some broken HTML changes its meaning each time it is read. A browser must see what was checked here.
  if (serialize(read(clean)) !== clean) refuse('broken HTML');
  return {
    html: clean,
    scripts: [
      ...(found.islands ? [...found.starters].map((code) => '<script>' + code + '</script>') : []),
      ...[...found.files].map((name) => '<script type="module" src="/' + name + '"></script>')
    ]
  };
}
function walk(node, found) {
  const kept = [];
  const all = [...node.childNodes];
  for (let child = all.shift(); child; child = all.shift()) {
    const tag = child.tagName;
    if (tag === 'script') {
      script(child, found);
      continue;
    }
    // It is in the theme's CSS file.
    if (tag === 'style' && child.childNodes.length === 1 && child.childNodes[0].value === islandStyle) continue;
    if (tag) element(child, tag, found.all);
    if (tag === 'astro-island') {
      const file = scriptFile.exec(child.attrs.find((a) => a.name === 'component-url')?.value ?? '')?.[1];
      if (!found.allow.has(file)) {
        // Other widgets of the website could start it, so only what it shows is left.
        all.unshift(...child.childNodes);
        continue;
      }
      found.islands++;
    }
    kept.push(child);
  }
  node.childNodes = kept;
  for (const child of kept) if (child.childNodes) walk(child, found);
}
function script(node, found) {
  const attrs = Object.fromEntries(node.attrs.map((a) => [a.name, a.value]));
  const code = node.childNodes.map((c) => c.value).join('');
  const names = Object.keys(attrs).join();
  if (names === '' && starters.has(code)) return found.starters.add(code);
  const file = scriptFile.exec(attrs.src ?? '')?.[1];
  if (code || !file || !found.all.has(file) || attrs.type !== 'module' || (names !== 'type,src' && names !== 'src,type'))
    refuse('a script that is not in its package');
  if (found.allow.has(file)) found.files.add(file);
}
function element(node, tag, scripts) {
  // The website puts its own parts in place of elements with these names.
  if (never.has(tag) || tag.startsWith('contentera-')) refuse('<' + tag.slice(0, 40) + '>');
  for (const { name, value, prefix } of node.attrs) {
    if (name === 'style') refuse('an inline style. Use a class instead');
    if (/^on/i.test(name)) refuse('the attribute "' + name.slice(0, 40) + '"');
    if (['formaction', 'action', 'ping', 'srcdoc', 'http-equiv'].includes(name)) refuse('the attribute "' + name + '"');
    // An animation in a drawing could change a link after this check.
    if (/^attributename$/i.test(name) && /href|^on/i.test(bare(value))) refuse('an animated link');
    if (addresses.has(name) || prefix === 'xlink') address(tag, name, value);
    if (tag === 'astro-island' && /url$/.test(name) && value && !scripts.has(scriptFile.exec(value)?.[1]))
      refuse('a script that is not in its package');
  }
}
