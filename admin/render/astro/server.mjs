/**
 * The Astro engine as a service of its own. It gets planned pages and their public content in the request,
 * answers with finished pages, and has no keys, no access to the CMS and no way out to the internet.
 */
import { createServer } from 'node:http';
import { readdir, readFile } from 'node:fs/promises';
import { limit, own, render } from '../../build-render/astro/server/entry.mjs';

const dir = new URL('../../build-render/astro/client/', import.meta.url);
const scripts = Object.fromEntries(
  await Promise.all((await readdir(dir)).map(async (name) => [name, await readFile(new URL(name, dir), 'utf8')]))
);
/** The scripts a page starts, and the ones those load. */
function needed(text, found = new Set()) {
  for (const [name] of text.matchAll(/site-[a-f0-9]{16}\.js/g))
    if (scripts[name] && !found.has(name)) {
      found.add(name);
      needed(scripts[name], found);
    }
  return found;
}
/** Builds the pages of `tree`, which the website service planned. Returns them by their IDs. */
export async function pages({ tree, data, faces, small, consent }) {
  const files = {};
  const sheets = {};
  // The website service wrote the cookie banner. Its values belong in the CSS files that are made here.
  for (const value of tree.values ?? []) own(value);
  let bytes = 0;
  for (const page of tree.pages) {
    const { id } = page.props.page;
    const { html, name, css } = await render({ tree, page, data, faces, small, consent });
    files[id] = html;
    sheets[name] = css;
    bytes += Buffer.byteLength(files[id]);
    if (bytes > limit) throw Error('Release exceeds 64 MB.');
  }
  const names = [...needed(Object.values(files).join(''))].sort();
  return { files, sheets, scripts: Object.fromEntries(names.map((n) => [n, Buffer.from(scripts[n]).toString('base64')])) };
}
// Widgets read their pictures and items from one shared place, so websites are built one after another.
let last = Promise.resolve();
const queued = (job) => (last = last.then(job, job));

export const engine = createServer(async (req, res) => {
  res.setHeader('Content-Type', 'application/json');
  try {
    if (req.method === 'GET' && req.url === '/health') return res.end('{}');
    if (req.method !== 'POST' || req.url !== '/pages') {
      res.writeHead(404);
      return res.end('{}');
    }
    let bytes = 0;
    const chunks = [];
    for await (const chunk of req) {
      bytes += chunk.length;
      if (bytes > 32000000) {
        res.writeHead(413);
        return res.end('{}');
      }
      chunks.push(chunk);
    }
    const job = JSON.parse(Buffer.concat(chunks).toString());
    res.end(JSON.stringify(await queued(() => pages(job))));
  } catch (e) {
    console.error(e);
    res.writeHead(422);
    res.end('{}');
  }
}).listen(Number(process.env.ENGINE_PORT ?? 8084));
