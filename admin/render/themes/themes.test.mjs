/**
 * The closed builder: real Astro components work in it, and a harmful theme gets nothing. Every way out that we
 * know has a test here. Add one for each new idea.
 */
import { after, before, describe, test as alone } from 'node:test';
import assert from 'node:assert/strict';
import { request } from 'node:http';
import { mkdir, mkdtemp, readdir, rm, writeFile } from 'node:fs/promises';
import { readFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { once } from 'node:events';
import { compile, pages } from './builder.mjs';
import { check } from './check.mjs';
import { checkStyles, sectionsOf } from './package.mjs';
import { page, theme } from './sample.mjs';

// Most tests wait for a compiler in another process, so a few run at the same time.
const test = (name, work) => jobs.push([name, work]);
const jobs = [];
let made, dir;
const names = () => Object.keys(made.scripts);
before(async () => {
  dir = await mkdtemp(join(tmpdir(), 'themes-test-'));
  made = await compile(theme);
});
after(() => rm(dir, { recursive: true, force: true }));
/** A theme of one section with this code. */
const one = (code, body = '<p>{r}</p>') => ({ 'sections/X.astro': '---\n' + code + '\n---\n' + body });
const x = [[{ name: 'X', props: {} }]];
/** The words that the harmful code managed to put on the page. */
async function attempt(code, ms) {
  const { server } = await compile(one(code));
  return (await pages({ server, pages: x }, ms))[0][0].html.replace(/<[^>]+>/g, '');
}

test('the closed engine writes what Astro writes', async () => {
  for (const [path, code] of Object.entries(made.server)) {
    await mkdir(dirname(join(dir, path)), { recursive: true });
    await writeFile(join(dir, path), code);
  }
  const { render } = await import(join(dir, 'entry.mjs'));
  const jobs = [page(1), page(2, 40)];
  const closed = await pages({ server: made.server, scripts: names(), pages: jobs, allow: names() });
  for (const [i, job] of jobs.entries()) {
    const plain = (await render(job, '<!--cut-->')).split('<!--cut-->').map((h) => check(h.trim(), names(), names()));
    assert.deepEqual(closed[i], plain);
  }
  assert.match(closed[0][0].html, /Kyoto &lt;Walks&gt; 1/);
  assert.match(closed[0][1].html, /Day: 3/);
  assert.match(closed[0][2].html, /Liked 3 times/);
});
test('styles are in one text and scripts are files', () => {
  for (const part of ['.head', '.row', '.like', 'astro-island']) assert.ok(made.css.includes(part), part);
  assert.ok(names().length >= 3);
});
test('without permission no script is left, and components still show', async () => {
  const [[header, list, like]] = await pages({ server: made.server, scripts: names(), pages: [page(1)] });
  assert.deepEqual([header, list, like].flatMap((s) => s.scripts), []);
  assert.doesNotMatch(header.html + list.html + like.html, /<script|<style| style=|<astro-island/);
  assert.match(like.html, /Liked 3 times/);
});
test('each script is allowed by itself', async () => {
  const { entries, uses } = made;
  assert.deepEqual(Object.keys(entries).sort(), ['parts/Count.svelte', 'sections/List.astro']);
  assert.deepEqual(uses, { Header: [], Like: ['parts/Count.svelte'], List: ['sections/List.astro'] });
  const draw = async (file) => (await pages({ server: made.server, scripts: names(), pages: [page(1)], allow: entries[file].files }))[0];
  const [, list, like] = await draw('sections/List.astro');
  assert.deepEqual([list.scripts, like.scripts], [['<script type="module" src="/' + entries['sections/List.astro'].names[0] + '"></script>'], []]);
  assert.doesNotMatch(like.html, /<astro-island/);
  const [, quiet, count] = await draw('parts/Count.svelte');
  assert.deepEqual(quiet.scripts, []);
  assert.match(count.html, /<astro-island/);
  assert.ok(count.scripts.length && count.scripts.every((s) => s.startsWith('<script>')));
});
test('people read the script that runs, as its author wrote it', () => {
  const source = theme['sections/List.astro'];
  assert.match(made.entries['sections/List.astro'].code, /^for \(const b of document\.querySelectorAll\('\[data-less\]'\)\)\n {2}b\./);
  assert.ok(source.includes(made.entries['sections/List.astro'].code.split('\n')[0]));
  assert.equal(made.entries['parts/Count.svelte'].code, theme['parts/Count.svelte']);
  assert.ok(made.entries['parts/Count.svelte'].size > 10000);
});
test('a permission belongs to the code of the script and to what it imports', async () => {
  const files = { 'sections/A.astro': '<p>a</p><script>import { b } from "../parts/b"; b();</script>', 'parts/b.ts': 'export const b = () => console.log(1);' };
  const digest = async (edit) => (await compile({ ...files, ...edit })).entries['sections/A.astro'].digest;
  const first = await digest({});
  assert.equal(await digest({ 'sections/A.astro': files['sections/A.astro'].replace('<p>a</p>', '<h2>Other</h2>'), 'styles.css': 'p{color:red}' }), first);
  assert.notEqual(await digest({ 'parts/b.ts': 'export const b = () => console.log(2);' }), first);
  assert.notEqual(await digest({ 'sections/A.astro': files['sections/A.astro'].replace('b();', 'b(); b();') }), first);
});
test('installing refuses a script from another website', async () => {
  for (const code of ['import "https://a.example/x.js";', 'await import("https://a.example/x.js");'])
    await assert.rejects(compile({ 'sections/A.astro': '<p>a</p><script>' + code + '</script>' }), /cannot import/, code);
});
test('a component script is on a page once, also when the section is there twice', async () => {
  const [, list] = page(1);
  const [parts] = await pages({ server: made.server, scripts: names(), pages: [[list, list]], allow: names() });
  assert.equal(parts.flatMap((p) => p.scripts).length, 1);
});
test('the author learns what is wrong in the code', () =>
  assert.rejects(compile(one('const r = ;')), /could not be compiled: sections\/X\.astro:2:10 .*Unexpected token$/));
test('an unknown section and a failing component are explained', async () => {
  await assert.rejects(pages({ server: made.server, pages: [[{ name: 'Nope', props: {} }]] }), /no section "Nope"/);
  await assert.rejects(attempt('const r = Astro.props.missing.name;'), /The theme failed: .*name/);
});

const refused = {
  'a file by its place': one('import r from "/etc/passwd?raw";'),
  'a file by steps up': one('import r from "../../../../../../../../../../etc/passwd?raw";'),
  'a file above the package': one('import r from "../../pages/index.astro";'),
  'its own code as text': one('import r from "./X.astro?raw";'),
  'files by a pattern': one('const r = JSON.stringify(import.meta.glob("/../../etc/pass*", { query: "?raw", eager: true }));'),
  'the settings of the build': one('const r = JSON.stringify(import.meta.env);'),
  'files of Node': one('import fs from "node:fs"; const r = fs.readFileSync("/etc/passwd", "utf8");'),
  'files of Node, short': one('import fs from "fs"; const r = fs.readFileSync("/etc/passwd", "utf8");'),
  'a package': one('import t from "typescript"; const r = t.version;'),
  'settings of Astro': one('import * as e from "astro/config"; const r = typeof e;'),
  'secrets of Astro': one('import * as e from "astro:env/server"; const r = JSON.stringify(e);'),
  'a package, passed on': { ...one('import { r } from "../parts/a";'), 'parts/a.ts': 'export { version as r } from "typescript";' },
  'a file in styles': { 'sections/X.astro': '<p>x</p><style>@import "/etc/passwd";</style>' },
  'a file near the styles': { 'sections/X.astro': '<p>x</p><style>@import "../../../entry.mjs";</style>' },
  'a file in styles, spelled otherwise': { 'sections/X.astro': '<p>x</p><style>@\\69mport "/etc/passwd";</style>' },
  'a file in a CSS file': { ...one('import "../a.css";'), 'a.css': '@import "../../../../etc/passwd";' },
  'a picture outside the package': { 'sections/X.astro': '<p>x</p><style>p { background: url(../../../../../../etc/passwd) }</style>' },
  'a source map outside the package': { ...one('import "../a.css";'), 'a.css': 'p { color: red }\n/*# sourceMappingURL=../../../../etc/passwd */' },
  'a file in a script': { 'sections/X.astro': '<p>x</p><script>import r from "/etc/passwd?raw"; console.log(r)</script>' },
  'a file as a script': { 'sections/X.astro': '<p>x</p><script src="/etc/passwd"></script>' },
  'a file in a Svelte component': { ...one('import A from "../parts/A.svelte";', '<A />'), 'parts/A.svelte': '<script>import r from "/etc/passwd?raw";</script>{r}' }
};
for (const [what, files] of Object.entries(refused))
  test('installing refuses ' + what, () => assert.rejects(compile(files), { name: 'Error', message: /cannot (import|use|read)/ }));

test('installing refuses names that tools read by themselves or that lead out', () => {
  const good = { 'sections/A.astro': '' };
  for (const path of ['../a.ts', '/a.ts', 'a/../../b.ts', 'a\\b.ts', '.env', '.npmrc', 'a/.b.ts', 'package.json', 'parts/tsconfig.json',
    'astro.config.mjs', 'svelte.config.js', 'a.module.css', 'x.scss', 'x.node', 'x.sh', 'a\0.ts', '__proto__'])
    assert.throws(() => sectionsOf(Object.fromEntries([...Object.entries(good), [path, '']])), /cannot have|no files/, path);
  assert.throws(() => sectionsOf({}), /no section/);
  assert.throws(() => sectionsOf({ 'sections/a.astro': '' }), /no section/);
  assert.throws(() => sectionsOf({ ...good, 'Sections/A.astro': '' }), /Two files/);
  assert.throws(() => sectionsOf({ ...good, 'a.css': 'x'.repeat(600000) }), /too large/);
  assert.throws(() => sectionsOf({ ...good, 'a.css': 5 }), /cannot have/);
  assert.deepEqual(sectionsOf({ ...good, 'parts/a.ts': '' }), ['A']);
});
test('styles load nothing from other addresses', () => {
  for (const css of ['@import url(https://a.example/x.css);', 'p{background:url(//a.example/x.png)}', 'p{background:url("HTTPS://a.example/x")}',
    'p{background:\\75rl(\\68ttps://a.example)}', 'p{background:image-set("https://a.example/x" 1x)}', 'p{background:url(ht\\tps:/\\/a.example)}'])
    assert.throws(() => checkStyles(css), /other addresses/, css);
  checkStyles('p{color:red;background:url("data:image/svg+xml,%3Csvg xmlns=\'http://www.w3.org/2000/svg\'/%3E")}');
});

test('a theme sees no files, settings, network or other code', async () => {
  const word = (code) => 'let r; try { ' + code + ' } catch (e) { r = "refused"; }';
  const load = (name) => word(`const n = ${JSON.stringify(name)}; r = Object.keys(await import(/* @vite-ignore */ n)).join();`);
  for (const name of ['node:fs', 'fs', 'node:child_process', '/etc/passwd', '../../../../etc/passwd', 'file:///etc/passwd', 'std', 'os'])
    assert.equal(await attempt(load(name)), 'refused', name);
  assert.equal(await attempt(word('r = (await fetch("http://169.254.169.254/")).status;')), 'refused');
  assert.equal(await attempt(word('r = (0, eval)("process").mainModule.require("fs");')), 'refused');
  assert.equal(await attempt(word('r = (0, eval)("require")("fs");')), 'refused');
  assert.equal(await attempt('const r = JSON.stringify((0, eval)("process").env);'), '{}');
  assert.equal(
    await attempt('const g = (function () {}).constructor("return this")(); const r = ["require", "Deno", "Bun", "std", "os", "Worker", "WebAssembly", "XMLHttpRequest", "WebSocket", "Buffer"].filter((k) => k in g).join() || "nothing";'),
    'nothing'
  );
});
const endless = {
  'an endless loop': ['let r = 0; for (;;) r++;', /too long/],
  'an endless chain of promises': ['let r = 0; const f = () => (r++, Promise.resolve().then(f)); await f();', /too (long|much memory)/],
  'a search that never ends': ['const r = /^(a+)+$/.test("a".repeat(60) + "b");', /too long/],
  'a wait for nothing': ['const r = await new Promise(() => {});', /never happens/],
  'filling the memory': ['const r = []; for (;;) r.push(new Array(1e5).fill("x" + r.length));', /too (long|much memory)/],
  'calls without end': ['const f = (n) => f(n + 1) + 1; const r = f(0);', /The theme failed/],
  'a page without end': ['const r = "x".repeat(4e7);', /too (long|large|much memory)/]
};
for (const [what, [code, message]] of Object.entries(endless))
  test('stops ' + what, async () => {
    const started = Date.now();
    await assert.rejects(attempt(code, 1500), message);
    assert.ok(Date.now() - started < 20000);
  });
test('the memory of a theme has a limit that holds', async () => {
  const { server } = await compile(one('const all = []; try { for (;;) all.push(new Uint8Array(1e6)); } catch {} const r = all.length;'));
  const used = Number((await pages({ server, pages: x }))[0][0].html.replace(/<[^>]+>/g, ''));
  assert.ok(used > 20 && used < 128, used + ' MB');
});
test('addresses and texts work without a browser or Node', async () => {
  const code = `const u = new URL('../b/./c?x=1&y=a+b#z', 'https://user@Example.org:81/a/d/e');
const r = [u.href, u.host, u.port, u.searchParams.get('y'), URL.canParse('x'), new TextDecoder().decode(new TextEncoder().encode('Kyōto'))].join(' ');`;
  assert.equal(await attempt(code), 'https://example.org:81/a/b/c?x=1&amp;y=a+b#z example.org:81 81 a b false Kyōto');
  await assert.rejects(attempt('const r = new Intl.NumberFormat("vi").format(5);'), /Intl is not available/);
});
test('nothing stays from one job to the next', async () => {
  const { server } = await compile(one('globalThis.n = (globalThis.n ?? 0) + 1; const r = globalThis.n;'));
  const job = () => pages({ server, pages: [...x, ...x] });
  const first = await job();
  assert.match(first[1][0].html, />2</);
  assert.deepEqual(await job(), first);
});
test('a theme cannot fake the answer', async () => {
  for (const code of ['JSON.stringify = () => "[1]"; const r = 1;', 'JSON.stringify = () => "no"; const r = 1;']) {
    const { server } = await compile(one(code));
    await assert.rejects(pages({ server, pages: x }), /not a page/);
  }
  const { server } = await compile(one('', '<Fragment set:html={Astro.locals.mark} />'));
  await assert.rejects(pages({ server, pages: x }), /mixed up/);
});

const bad = {
  'a part of the website': '<contentera-box data-n="0"></contentera-box>',
  'a script': '<script>alert(1)</script>',
  'a script from elsewhere': '<script type="module" src="https://a.example/x.js"></script>',
  'an unknown script': '<script type="module" src="/site-0000000000000000.js"></script>',
  'a script in a drawing': '<svg><script>alert(1)</script></svg>',
  'an event': '<img src="/a.png" onerror="alert(1)">',
  'an event in a drawing': '<svg><g onload="alert(1)"></g></svg>',
  'a script link': '<a href="java\tscript:alert(1)">x</a>',
  'a data link': '<a href="data:text/html,x">x</a>',
  'a script link in a drawing': '<svg><a xlink:href="javascript:alert(1)">x</a></svg>',
  'a drawing from elsewhere': '<svg><use href="https://a.example/x.svg#a"></use></svg>',
  'a link that changes': '<svg><a><set attributeName="href" to="javascript:alert(1)"></set></a></svg>',
  'an inline style': '<p style="color:red">x</p>',
  'a style element': '<style>p{color:red}</style>',
  'a form': '<form action="https://a.example"><input name="password"></form>',
  'a button that sends': '<button formaction="https://a.example">x</button>',
  'a frame': '<iframe src="https://a.example"></iframe>',
  'an object': '<object data="/x"></object>',
  'a base address': '<base href="https://a.example/">',
  'a redirect': '<meta http-equiv="refresh" content="0;url=https://a.example">',
  'a stylesheet': '<link rel="stylesheet" href="https://a.example/x.css">',
  'a picture from elsewhere': '<img src="https://a.example/x.png">',
  'a picture from elsewhere, short': '<img src="/\\a.example/x.png">',
  'pictures from elsewhere': '<img srcset="/a.png 1x, //a.example/x.png 2x">',
  'a fake component': '<astro-island component-url="https://a.example/x.js" client="load"></astro-island>',
  'hidden parts': '<template><script>alert(1)</script></template>',
  'text that turns into elements': '<noscript><p title="</noscript><img src=x onerror=alert(1)>"></noscript>',
  'formulas': '<math><mtext><table><mglyph><style><img src=x onerror=alert(1)></style></mglyph></table></mtext></math>'
};
for (const [what, html] of Object.entries(bad))
  test('the website refuses ' + what, () => {
    for (const allow of [['site-1111111111111111.js'], []]) assert.throws(() => check(html, ['site-1111111111111111.js'], allow), /not allowed/);
  });
test('a section cannot close the elements around it', () => {
  assert.equal(check('</div></main><p>x', []).html, '<p>x</p>');
  const fine = '<section class="a"><a href="/b?c=1&amp;d=2">x</a><a href="mailto:a@b.example">y</a><img src="/a.png" srcset="/a.png 1x, /b.png 2x" alt=""><svg viewBox="0 0 1 1"><use href="#a"></use></svg></section>';
  assert.equal(check(fine, []).html, fine);
});

test('the service answers through its socket file', async () => {
  const socketPath = (process.env.THEMES_SOCKET = join(dir, 'builder.sock'));
  const { builder, engine } = await import('./server.mjs');
  if (!builder.listening) await once(builder, 'listening');
  const ask = (path, body, method = 'POST') =>
    new Promise((ok, no) => {
      const req = request({ socketPath, path, method, agent: false }, async (res) => {
        let text = '';
        for await (const part of res) text += part;
        ok([res.statusCode, JSON.parse(text)]);
      });
      req.on('error', no).end(body && JSON.stringify(body));
    });
  try {
    assert.deepEqual(await ask('/health', undefined, 'GET'), [200, { engine }]);
    const [status, { server, sections }] = await ask('/compile', { files: one('const r = 7;') });
    assert.deepEqual([status, sections], [200, ['X']]);
    assert.match((await ask('/pages', { server, pages: x }))[1].pages[0][0].html, />7</);
    assert.deepEqual(await ask('/compile', { files: {} }), [422, { error: 'The theme has no section. Add a file such as sections/Header.astro.' }]);
    assert.equal((await ask('/constructor', {}))[0], 404);
    assert.equal((await ask('/pages', { server, pages: Array(101).fill([]) }))[0], 422);
  } finally {
    builder.close();
  }
});
test('the image has the same packages as the admin', async () => {
  const at = (path) => JSON.parse(readFileSync(new URL(path, import.meta.url), 'utf8'));
  const { dependencies } = at('package.json');
  for (const [name, version] of Object.entries(dependencies))
    assert.equal(at('../../node_modules/' + name + '/package.json').version, version, name);
  assert.ok((await readdir(new URL('.', import.meta.url))).includes('pnpm-lock.yaml'));
});

describe('themes', { concurrency: 4 }, () => jobs.forEach(([name, work]) => alone(name, work)));
