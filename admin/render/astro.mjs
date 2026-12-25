/** Asks the Astro engine for pages. See astro/server.mjs. */
import { valuesIn } from '../build-render/compiler.js';
/** The address of the Astro engine, such as http://astro:8084. */
const address = () => process.env.ASTRO_URL || '';
/** The most pages and characters that one request asks for. */
const most = 100;
const heavy = 8000000;
/**
 * Pages of `tree`, by their IDs. The engine gets them in groups, each with the pictures and items it needs,
 * because a website can have thousands of pages.
 */
export async function astroPages(tree, data, job) {
  const { pages } = tree;
  const shared = around(tree);
  const groups = [];
  let size = Infinity;
  for (const { props, interactive, light, drawn, scripts, media, bindings } of pages) {
    const page = { props, interactive, light, drawn, scripts };
    const length = JSON.stringify(page).length;
    if (size + length > heavy || groups.at(-1).pages.length >= most) {
      groups.push({ pages: [], media: new Set(), tables: new Set() });
      size = 0;
    }
    const group = groups.at(-1);
    size += length;
    group.pages.push(page);
    for (const id of media) group.media.add(id);
    for (const b of bindings) group.tables.add(JSON.stringify(b));
  }
  const made = { files: {}, sheets: {}, scripts: {} };
  for (const { pages, media, tables } of groups) {
    const some = (all, keys) => Object.fromEntries([...keys].map((k) => [k, all?.[k]]));
    const facts = {
      ...data,
      images: some(data.images, media),
      tables: some(data.tables, tables),
      shared: some(data.shared, pages.map((p) => p.props.page.id))
    };
    const part = await ask({ ...job, tree: { ...shared, pages }, data: facts });
    for (const kind of Object.keys(made)) Object.assign(made[kind], part[kind]);
  }
  return made;
}
/** What the engine needs to know besides the pages. */
export const around = ({ site, styles, boxes, paths, connected, seo, visits, test, feeds, app, look }) => ({
  site,
  styles,
  boxes,
  paths,
  connected,
  seo,
  visits,
  look,
  test,
  app: app && { name: app.name, color: app.color, offer: app.offer, script: app.script },
  feeds: feeds.map(({ path, title }) => ({ path, title })),
  values: valuesIn((connected?.banner ?? []).join('') + (app?.offer ?? ''))
});
async function ask(job) {
  const fail = (message) => {
    throw Object.assign(Error(message), { status: 503 });
  };
  const engine = address();
  if (!engine) fail('The Astro engine is not set up. Start it, or choose the Svelte engine for this website.');
  let response;
  try {
    response = await fetch(engine + '/pages', {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify(job),
      redirect: 'error',
      signal: AbortSignal.timeout(60000)
    });
  } catch {
    fail('The Astro engine does not answer. Check that it is running.');
  }
  if (!response.ok) throw Error('Astro build failed (' + response.status + ').');
  return response.json();
}
