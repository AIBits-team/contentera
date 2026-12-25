/** Installing a theme and publishing with it. The builder is the real one, in this process. */
import { after, before, test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdtemp, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { once } from 'node:events';
import { allowScripts, compile, plan, prepare, starter, unzipSync, upgrade, within, zipSync } from '../build-render/compiler.js';
import { open } from './pack.mjs';
import { drawingOf, Themes } from './themed.mjs';

const text = (s) => new TextEncoder().encode(s);
const sample = unzipSync(await readFile(new URL('../build-render/field-notes.zip', import.meta.url)));
const change = (files) => Buffer.from(zipSync(Object.fromEntries(Object.entries({ ...sample, ...files }).filter(([, f]) => f))));
const json = (edit) => {
  const data = JSON.parse(new TextDecoder().decode(sample['theme.json']));
  edit(data);
  return text(JSON.stringify(data));
};
let dir, themes, builder, card;
before(async () => {
  dir = await mkdtemp(join(tmpdir(), 'themed-'));
  process.env.THEMES_SOCKET = join(dir, 'b.sock');
  ({ builder } = await import('./themes/server.mjs'));
  if (!builder.listening) await once(builder, 'listening');
  themes = new Themes(dir);
  await themes.init();
  const found = await themes.check(change({}));
  card = await themes.install(found.token, 'Mika');
});
after(async () => {
  builder.close();
  await rm(dir, { recursive: true, force: true });
});
const ref = { id: 'field-notes', version: '1.3.0', name: 'Field Notes' };
/** A website with the theme, as the document that Studio saves. */
function website(edit = () => {}) {
  const site = upgrade(starter(), 'Kyoto');
  site.engine = 'astro';
  site.package = ref;
  site.pages[0].blocks.push({ kind: 'Theme section', own: { theme: ref.id, name: 'FieldLog' }, heading: 'Log', text: '', color: '#ffffff', image: '', settings: { entries: [{ label: 'Monday', detail: 'Rain', url: '', image: '' }] } });
  site.pages[0].grids.push({ ...site.pages[0].grids[0], counts: [1] });
  edit(site);
  return site;
}
async function draw(site) {
  const pack = await themes.ready(ref);
  const tree = plan(site, undefined, pack.manifest);
  await prepare(tree);
  await themes.dress(tree, pack, {});
  return { tree, pack };
}

test('the sample theme has what the install dialog says', () => {
  assert.equal(card.name, 'Field Notes');
  assert.deepEqual(Object.values(card.sections).flatMap((s) => s.replaces ?? []), ['Header', 'Hero', 'Features', 'Testimonials', 'Newsletter', 'Call to action', 'Footer']);
  assert.deepEqual([card.fonts, card.pictures, card.font], [1, 1, 'Newsreader']);
  assert.match(card.preview, /^data:image\/webp;base64,/);
});
test('every theme that comes with Contentera can be installed', async () => {
  const samples = JSON.parse(await readFile(new URL('../build-render/samples.json', import.meta.url)));
  assert.deepEqual(samples.map((s) => s.id), ['field-notes', 'signboard']);
  const { theme } = await themes.check(await readFile(new URL('../build-render/signboard.zip', import.meta.url)));
  assert.deepEqual([theme.name, theme.font, theme.sections.Hours.label], ['Signboard', 'Archivo', 'Opening hours']);
});
test('a page has the theme in place of the standard widgets, with its styles, and nothing of its code', async () => {
  const site = website((s) => {
    const hero = s.pages[0].blocks.find((b) => b.kind === 'Hero');
    hero.themed = { 'field-notes': { kicker: 'No. <12>', picture: 'Left' } };
  });
  const { tree } = await draw(site);
  const { files, sheets } = compile(tree, { images: {}, stories: [] }, 'runtime.mjs');
  const html = files['/'];
  assert.match(html, /<p class="kicker"[^>]*>No\. &lt;12&gt;<\/p>/);
  assert.match(html, /<h1 class="big"[^>]*>Kyoto, slowly\.<\/h1>/);
  assert.equal(html.match(/<h1/g).length, 1);
  assert.match(html, /<div class="theme" role="banner">/);
  assert.match(html, /<img src="\/img-[a-f0-9]{16}\.svg"/);
  assert.match(html, /Monday/);
  assert.doesNotMatch(html, /contentera-theme|x-theme|theme:assets|<script/);
  const css = sheets[/site-[a-f0-9]{16}\.css/.exec(html)[0]];
  assert.match(css, /:where\(\.theme\) \.kicker/);
  // Every rule of the theme stays inside its own sections.
  assert.doesNotMatch(css.slice(css.indexOf('.theme:not(.theme *){container')), /(^|})(h1|h2|img|a|:root|body)[,{]/);
});
test('the same section is drawn once, and a menu is the same on every page', async () => {
  const asked = [];
  const pack = await themes.ready(ref);
  const counting = new Themes(dir, (path, body) => (asked.push(...(body?.pages.flat() ?? [])), themes.ask(path, body)));
  const job = { name: 'Quote', props: { level: 2, heading: 'Said', text: '', entries: [] } };
  const html = await counting.draw(pack, [job, job, { ...job, props: { ...job.props, heading: 'Other' } }]);
  assert.equal(asked.length, 2);
  assert.deepEqual(html[0], html[1]);
  await counting.draw(pack, [job]);
  assert.equal(asked.length, 2);
});
const files = { viewer: 'parts/Viewer.astro', planner: 'parts/Planner.svelte' };
/** The website with permission for these scripts of the installed theme. */
async function allowing(names, edit = (s) => s) {
  const { scripts } = drawingOf(await themes.ready(ref));
  return website((site) => {
    const [home] = site.pages;
    home.blocks.push({ kind: 'Theme section', own: { theme: ref.id, name: 'Itinerary' }, heading: 'Day', text: '', color: '#ffffff', image: '', settings: { entries: [{ label: '7:30', detail: 'Moss garden', url: '', image: '' }] } });
    home.grids.push({ ...home.grids[0], counts: [1] });
    home.blocks.find((b) => b.kind === 'Hero').image = 'cover';
    site.package = edit(allowScripts(site, scripts.filter((s) => names.includes(s.file))).package);
  });
}
async function shown(site) {
  const pack = await themes.ready(ref);
  const tree = plan(site, undefined, pack.manifest);
  await prepare(tree);
  const images = { cover: { src: '/img-0123456789abcdef.webp', alt: 'Gate' } };
  const scripts = await themes.dress(tree, pack, images);
  return { html: compile(tree, { images, stories: [] }, 'runtime.mjs').files['/'], scripts, pack };
}
test('a script is on the page only with permission for the code it has now', async () => {
  const off = await shown(await allowing([]));
  assert.doesNotMatch(off.html, /<script|astro-island|data-viewer|type="checkbox"/);
  assert.match(off.html, /Moss garden/);
  assert.deepEqual(off.scripts, {});

  const both = await shown(await allowing(Object.values(files)));
  const { entries } = both.pack.made;
  assert.match(both.html, /type="checkbox"/);
  assert.match(both.html, /data-viewer/);
  assert.equal(both.html.match(/<script type="module"/g).length, 1);
  assert.deepEqual(Object.keys(both.scripts).sort(), [...new Set(Object.values(entries).flatMap((e) => e.files))].sort());
  // The scripts stand after everything that they look for.
  assert.ok(both.html.indexOf('<script') > both.html.lastIndexOf('data-viewer'));

  const one = await shown(await allowing([files.viewer]));
  assert.match(one.html, /data-viewer/);
  assert.doesNotMatch(one.html, /type="checkbox"|astro-island/);
  assert.deepEqual(Object.keys(one.scripts), entries[files.viewer].files);

  // Other code than the one that somebody read stays off.
  const other = await shown(await allowing(Object.values(files), (p) => ({ ...p, scripts: { ...p.scripts, [files.planner]: { ...p.scripts[files.planner], digest: 'a'.repeat(64) } } })));
  assert.doesNotMatch(other.html, /type="checkbox"|astro-island/);
  assert.match(other.html, /data-viewer/);
});
test('installing asks for the name of every script, and for no others', async () => {
  const without = change({ 'theme.json': json((t) => delete t.scripts[files.planner]) });
  await assert.rejects(themes.check(without), (e) => {
    assert.match(e.message, /The file parts\/Planner\.svelte has a script that theme\.json does not name/);
    assert.match(e.details.author.code, /"parts\/Planner\.svelte"/);
    return true;
  });
  const more = change({ 'theme.json': json((t) => (t.scripts['parts/Title.astro'] = { label: 'Title', does: 'Nothing' })) });
  await assert.rejects(themes.check(more), /names the script parts\/Title\.astro, but no section uses/);
});
test('a section that cannot be drawn is named, with its page', async () => {
  const broken = website((s) => (s.pages[0].blocks.at(-1).settings.entries[0].label = ' '));
  await assert.rejects(draw(broken), (e) => {
    assert.equal(e.status, 422);
    assert.match(e.message, /^Field Notes could not draw 1 page\. The section Field log on Home: One entry has no date\./);
    assert.deepEqual(e.details.theme.pages, [{ id: broken.pages[0].id, name: 'Home' }]);
    return true;
  });
});
test('sections of a theme that the website does not use are not on its pages', async () => {
  const site = website((s) => delete s.package);
  const { files } = compile(plan(site), { images: {}, stories: [] }, 'runtime.mjs');
  assert.doesNotMatch(files['/'], /Monday|Log</);
});
test('a newer builder compiles an installed theme again', async () => {
  const pack = await themes.ready(ref);
  await themes.write({ ...pack, engine: 'old', made: {} });
  const later = new Themes(dir);
  await later.init();
  assert.equal((await later.ready(ref)).made.css, pack.made.css);
});
test('a version is installed once and another file with its number is refused', async () => {
  assert.equal((await themes.check(change({}))).installed, true);
  await assert.rejects(themes.check(change({ 'styles.css': text('a{color:red}') })), /installed already, and this file is different/);
  const next = await themes.check(change({ 'theme.json': json((t) => (t.version = '1.4.0')) }));
  assert.deepEqual(next.versions, ['1.3.0']);
  await themes.install(next.token);
  assert.deepEqual(themes.list().map((t) => t.version), ['1.4.0', '1.3.0']);
  await assert.rejects(themes.install(next.token), /took too long/);
  await themes.remove({ id: ref.id, version: '1.4.0' });
  assert.equal(themes.list().length, 1);
  await assert.rejects(themes.read({ id: ref.id, version: '1.4.0' }), /not installed/);
  await assert.rejects(themes.read({ id: '../x', version: '1.0.0' }), /Choose an installed theme/);
});
test('a file in one folder works too', async () => {
  const inside = Object.fromEntries(Object.entries(sample).map(([n, f]) => ['notes/' + n, f]));
  const { manifest } = await open(Buffer.from(zipSync({ ...inside, '__MACOSX/notes/._theme.json': text('x') })));
  assert.equal(manifest.id, 'field-notes');
});
const refused = {
  'something else': [Buffer.from('hello'), /not a zip file/],
  'no theme.json': [Buffer.from(zipSync({ 'a.txt': text('x') })), /no theme\.json/],
  'a typing mistake': [change({ 'theme.json': text('{') }), /typing mistake/, 'theme.json'],
  'a section without a file': [change({ 'sections/Quote.astro': null }), /no sections\/Quote\.astro/],
  'a file without a section': [change({ 'sections/More.astro': text('<p>x</p>') }), /does not mention the section More/],
  'a program': [change({ 'run.sh': text('x') }), /cannot have the file "run\.sh"/],
  'a picture from another server': [
    change({ 'sections/Hero.astro': text('<p>x</p>\n<style>\n  p { background: url(\'https://example.com/hero.jpg\') }\n</style>') }),
    /section Hero loads a file from another server/, 'sections/Hero.astro', 3
  ],
  'a missing picture': [change({ 'assets/hills.svg': null }), /assets\/hills\.svg, which is not in it/, 'sections/Hero.astro'],
  'a script in a drawing': [change({ 'assets/hills.svg': text('<svg xmlns="http://www.w3.org/2000/svg">\n<script>1</script></svg>') }), /has a script/, 'assets/hills.svg', 2],
  'a drawing that loads something': [change({ 'assets/hills.svg': text('<svg><image href="https://a.example/x.png"/></svg>') }), /loads another file/],
  'a picture that is none': [change({ 'assets/a.png': text('no') }), /damaged/],
  'a font that is none': [change({ 'assets/newsreader.woff2': text('no') }), /font .* is damaged/]
};
for (const [what, [zip, message, file, line]] of Object.entries(refused))
  test('the check refuses ' + what, () =>
    assert.rejects(open(zip), (e) => {
      assert.equal(e.status, 422);
      assert.match(e.message, message);
      if (file) assert.equal(e.details.author.file, file);
      if (line) assert.equal(e.details.author.line, line);
      return true;
    }));
test('mistakes in the code tell their place', async () => {
  await assert.rejects(themes.check(change({ 'sections/Quote.astro': text('---\nconst a = ;\n---\n<p>x</p>') })), (e) => {
    assert.deepEqual(e.details.author, { file: 'sections/Quote.astro', line: 2, code: 'const a = ;' });
    return true;
  });
  await assert.rejects(themes.check(change({ 'sections/Quote.astro': text('---\nconst a = Astro.props.nothing.name;\n---\n<p>{a}</p>') })), /The section Testimonials cannot be drawn/);
});
test('the styles of a theme stay below its element', () => {
  const css = within(':root{--a:1}body h1,a:is(b,c){color:red}@media print{p{margin:0}}@keyframes x{from{top:0}}@font-face{src:url("data:,})")}', 'theme');
  assert.equal(css, ':where(.theme:not(.theme *)){--a:1}:where(.theme) h1,:where(.theme) a:is(b,c){color:red}@media print{:where(.theme) p{margin:0}}@keyframes x{from{top:0}}@font-face{src:url("data:,})")}');
});
test('without the builder the message says what to do', async () => {
  const before = process.env.THEMES_SOCKET;
  process.env.THEMES_SOCKET = join(dir, 'gone.sock');
  try {
    await assert.rejects(themes.ready(ref), { status: 503, message: /does not answer/ });
  } finally {
    process.env.THEMES_SOCKET = before;
  }
});
