import { readFile } from 'node:fs/promises';
import { compile, plan, prepare } from './compiler.js';

const scripts = ['runtime.mjs', 'site.js', 'consent.js'];
const own = (name) => readFile(new URL(name, import.meta.url));

export async function websiteFiles(document, images = {}) {
  const tree = plan(document);
  const { files: boxes, warnings, faults } = await prepare(tree);
  if (faults.length) throw new Error(faults.join(' '));
  // Entries of the CMS are not part of the website, so lists are empty here.
  const tables = Object.fromEntries(tree.pages.flatMap((p) => p.bindings).map((b) => [JSON.stringify(b), []]));
  const pictures = Object.fromEntries(tree.images.map((id) => [id, images[id] ?? drawn(id)]));
  const { files: pages, sheets } = compile(tree, { images: pictures, stories: [], tables }, 'runtime.mjs', JSON.parse(await own('fonts/faces.json')));
  const files = { ...boxes, ...sheets };
  for (const [path, html] of Object.entries(pages)) files[(path + '/index.html').replace(/^\/+/, '').replace(/\/+/g, '/')] = html;
  const text = Object.values(files).join('\n');
  for (const name of [...scripts, ...new Set(text.match(/font-[a-f0-9]{16}\.woff2/g))])
    if (text.includes(name)) files[name] = await own(name.startsWith('font-') ? 'fonts/' + name : name);
  if (tree.package) warnings.push('The sections of the theme ' + tree.package.name + ' are empty here. Only the website service draws them.');
  if (tree.images.some((id) => !images[id])) warnings.push('Grey areas stand for pictures that were not given.');
  if (tree.pages.some((p) => p.bindings.length || p.stories)) warnings.push('Lists of entries are empty here.');
  return { files, warnings };
}

/** A grey area in place of a picture. An address or picture in the document itself is used as it is. */
function drawn(id) {
  if (/^(https:|data:image\/)/.test(id)) return { src: id, alt: '' };
  const svg = '<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="800"><path fill="#c8ccd0" d="M0 0h1200v800H0z"/></svg>';
  return { src: 'data:image/svg+xml,' + encodeURIComponent(svg), alt: '' };
}
