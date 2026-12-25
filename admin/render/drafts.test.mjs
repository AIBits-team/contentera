/** Making a theme, by people in Studio and by agents over MCP: the real website service, engine and builder, with a stand-in CMS. */
import { after, before, test } from 'node:test';
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { mkdtemp, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { once } from 'node:events';
import { unzipSync } from '../build-render/compiler.js';
import { matches, may, tools } from './agents.mjs';
import { Drafts } from './drafts.mjs';
import { Themes } from './themed.mjs';

const people = {
  admin: { id: 'ana', admin: true, app_access: true, first_name: 'Ana', last_name: 'Reis' },
  editor: { id: 'mika', admin: false, app_access: true, first_name: 'Mika' },
  visitor: { id: 'vee', admin: false, app_access: false },
  agent: { id: 'ana', admin: false, app_access: true, first_name: 'Ana', agent: { id: 'a1' } },
  other: { id: 'zoe', admin: false, app_access: true, first_name: 'Zoe', agent: { id: 'a2' } },
  paused: { id: 'ana', admin: false, app_access: true, agent: { id: 'a3' } },
  narrow: { id: 'ana', admin: false, app_access: true, agent: { id: 'a4' } }
};
const agents = {
  agent: { id: 'a1', name: 'Theme author', status: 'active', capability_scope: { allow: ['themes.*'], deny: [] } },
  other: { id: 'a2', name: 'Other', status: 'active', capability_scope: null },
  paused: { id: 'a3', name: 'Paused', status: 'paused' },
  narrow: { id: 'a4', name: 'Narrow', status: 'active', capability_scope: { allow: ['items.*'] } }
};
let dir, cms, engine, live, control, builder, at, shown;
before(async () => {
  dir = await mkdtemp(join(tmpdir(), 'drafts-'));
  cms = createServer((req, res) => {
    const who = req.headers.authorization?.slice(7);
    const { pathname } = new URL(req.url, 'http://cms');
    const data = pathname === '/users/me' ? people[who] : pathname === '/agents/me' ? agents[who] : pathname.startsWith('/items/') ? [] : undefined;
    res.writeHead(data ? 200 : 403).end(JSON.stringify({ data }));
  }).listen(0, '127.0.0.1');
  await once(cms, 'listening');
  Object.assign(process.env, { ENGINE_PORT: '0', LIVE_PORT: '0', CONTROL_PORT: '0', THEMES_SOCKET: join(dir, 'b.sock'), RELEASE_DIR: join(dir, 'releases'), CMS_URL: 'http://127.0.0.1:' + cms.address().port });
  ({ engine } = await import('./astro/server.mjs'));
  ({ builder } = await import('./themes/server.mjs'));
  for (const s of [engine, builder]) if (!s.listening) await once(s, 'listening');
  process.env.ASTRO_URL = 'http://127.0.0.1:' + engine.address().port;
  ({ live, control } = await import('./server.mjs'));
  for (const s of [live, control]) if (!s.listening) await once(s, 'listening');
  at = 'http://127.0.0.1:' + control.address().port;
  shown = 'http://127.0.0.1:' + live.address().port;
});
after(async () => {
  for (const s of [cms, engine, live, control, builder]) {
    s?.close();
    s?.closeAllConnections();
  }
  await rm(dir, { recursive: true, force: true });
});
async function ask(action, options = {}, who = 'admin') {
  const r = await fetch(at + '/' + action, {
    method: 'POST',
    headers: { Origin: 'http://localhost:8081', Authorization: 'Bearer ' + who, 'Content-Type': 'application/json' },
    body: JSON.stringify({ id: '', options })
  });
  if (r.headers.get('content-type') === 'application/zip') return Buffer.from(await r.arrayBuffer());
  const answer = await r.json();
  if (!r.ok) throw Object.assign(Error(answer.error), { status: r.status, details: answer.details });
  return answer;
}
let count = 0;
async function rpc(method, params = {}, { who = 'agent', headers = {}, version = '2026-07-28' } = {}) {
  const modern = version === '2026-07-28';
  const _meta = { 'io.modelcontextprotocol/protocolVersion': version, 'io.modelcontextprotocol/clientInfo': { name: 'test', version: '1' }, 'io.modelcontextprotocol/clientCapabilities': {} };
  const r = await fetch(at + '/mcp', {
    method: 'POST',
    headers: {
      ...(who ? { Authorization: 'Bearer ' + who } : {}), 'Content-Type': 'application/json', Accept: 'application/json, text/event-stream',
      'MCP-Protocol-Version': version, ...(modern ? { 'Mcp-Method': method, ...(params.name ? { 'Mcp-Name': params.name } : {}) } : {}), ...headers
    },
    body: JSON.stringify({ jsonrpc: '2.0', id: ++count, method, params: modern ? { ...params, _meta } : params })
  });
  const text = await r.text();
  return { status: r.status, ...(text ? JSON.parse(text) : {}) };
}
async function use(name, args = {}, who = 'agent') {
  const { result, error } = await rpc('tools/call', { name, arguments: args }, { who });
  assert.ok(result, JSON.stringify(error));
  const [{ text }] = result.content;
  if (result.isError) return { error: text };
  return /^[{[]/.test(text) ? JSON.parse(text) : text;
}
const notes = { id: 'field-notes', version: '1.3.0' };
const read = (files, path) => files.find((f) => f.path === path)?.text;

test('a copy of a theme can be changed, checked, drawn and installed', async () => {
  const { draft, files } = await ask('theme-draft-start', { theme: notes, name: 'Kyoto Notes' }, 'editor');
  assert.deepEqual([draft.name, draft.theme, draft.version, draft.from, draft.by, draft.revision], ['Kyoto Notes', 'kyoto-notes', '1.0.0', 'Field Notes 1.3.0', 'Mika', 1]);
  assert.equal(JSON.parse(read(files, 'theme.json')).author, 'Mika');
  assert.equal(files.find((f) => f.path === 'assets/newsreader.woff2').text, undefined);
  const hero = read(files, 'sections/Hero.astro').replace('border-radius: var(--theme-corners)', 'border-radius: 48px');
  // Not saved yet, but the preview can already show it.
  const tried = await ask('theme-draft-check', { id: draft.id, files: { 'sections/Hero.astro': hero } }, 'editor');
  assert.match(tried.pack.css, /border-radius:48px/);
  assert.doesNotMatch((await ask('theme-draft-check', { id: draft.id }, 'editor')).pack.css, /border-radius:48px/);
  const [html] = (await ask('theme-draft-draw', { digest: tried.digest, jobs: [{ name: 'Hero', props: { level: 1, heading: 'Kyoto', text: '', html: null, image: null, buttons: [], links: [], entries: [], fields: { kicker: '', picture: 'None' }, settings: {}, buttonStyle: 'theme' } }] }, 'editor')).html;
  assert.match(html, /<h1[^>]*>Kyoto<\/h1>/);
  const saved = await ask('theme-draft-write', { id: draft.id, revision: 1, files: { 'sections/Hero.astro': hero } }, 'editor');
  assert.equal(saved.draft.revision, 2);
  await assert.rejects(ask('theme-draft-write', { id: draft.id, revision: 1, files: { 'styles.css': '' } }), { status: 409, message: /Somebody else changed/ });
  const zip = unzipSync(await ask('theme-draft-zip', { id: draft.id }, 'editor'));
  assert.equal(Buffer.from(zip['sections/Hero.astro']).toString(), hero);
  await assert.rejects(ask('theme-draft-install', { id: draft.id, revision: 2 }, 'editor'), { status: 403 });
  await assert.rejects(ask('theme-draft-install', { id: draft.id, revision: 1 }), { status: 409 });
  const { theme } = await ask('theme-draft-install', { id: draft.id, revision: 2 });
  assert.deepEqual([theme.id, theme.version], ['kyoto-notes', '1.0.0']);
  assert.deepEqual((await ask('theme-drafts')).drafts, []);
  // The installed theme can be the start of its next version.
  const next = await ask('theme-draft-start', { theme: { id: 'kyoto-notes', version: '1.0.0' }, next: true });
  assert.deepEqual([next.draft.theme, next.draft.version], ['kyoto-notes', '1.1.0']);
  assert.equal(read(next.files, 'sections/Hero.astro'), hero);
  await ask('theme-draft-remove', { id: next.draft.id });
  await assert.rejects(ask('theme-draft', { id: next.draft.id }), { status: 404 });
});
test('a mistake names its file and line, and does not stop anybody from saving', async () => {
  const { draft } = await ask('theme-draft-start', { name: 'Café Đỏ' });
  assert.equal(draft.theme, 'cafe-do');
  const broken = "---\nconst { heading } = Astro.props;\nconst a = ;\n---\n<h1>{heading}</h1>";
  await ask('theme-draft-write', { id: draft.id, revision: 1, files: { 'sections/Hero.astro': broken } });
  await assert.rejects(ask('theme-draft-check', { id: draft.id }), (e) => {
    assert.deepEqual(e.details.author, { file: 'sections/Hero.astro', line: 3, code: 'const a = ;' });
    return true;
  });
  await ask('theme-draft-write', { id: draft.id, revision: 2, files: { 'theme.json': '{\n  "id": "x",\n  oops\n}' } });
  await assert.rejects(ask('theme-draft-check', { id: draft.id }), (e) => e.details.author.file === 'theme.json' && e.details.author.line === 3);
  // The list keeps the last name that could be read.
  assert.equal((await ask('theme-drafts')).drafts[0].name, 'Café Đỏ');
  for (const [files, message] of [
    [{ 'run.sh': 'x' }, /cannot have the file/],
    [{ '../out.css': 'x' }, /cannot have the file/],
    [{ 'theme.json': null }, /needs its theme\.json/],
    [{ 'assets/a.png': 'text' }, /as base64/]
  ])
    await assert.rejects(ask('theme-draft-write', { id: draft.id, revision: 3, files }), message);
  await assert.rejects(ask('theme-draft', { id: '../themes/field-notes@1.3.0' }), { status: 404 });
  await ask('theme-draft-remove', { id: draft.id });
});
const brand = {
  name: 'Harbor', description: 'Clear and open',
  colors: { main: '#0b5563', paper: '#ffffff', text: '#0d2b32', dark: { main: '#8fd0dc', paper: '#0b1d22', text: '#eaf3f4' } },
  fonts: { headings: 'Manrope', text: 'Inter' }, shapes: { corners: 18, spacing: 24, shadow: 4 }
};
test('a brand becomes a theme, with the standard design or on another theme', async () => {
  const plain = await ask('theme-draft-start', { brand });
  const { theme, pack } = await ask('theme-draft-check', { id: plain.draft.id });
  assert.deepEqual([theme.sections, theme.shapes.corners, pack.fonts.headings], [{}, 18, 'Manrope']);
  const installed = await ask('theme-draft-install', { id: plain.draft.id, revision: 1 });
  assert.equal(installed.theme.name, 'Harbor');
  const based = await ask('theme-draft-start', { brand: { ...brand, name: 'Ledger' }, theme: notes });
  const made = await ask('theme-draft-check', { id: based.draft.id });
  assert.deepEqual([made.theme.name, made.theme.colors.main, made.pack.fonts.headings, made.theme.preview], ['Ledger', '#0b5563', 'Manrope', undefined]);
  assert.ok(made.theme.sections.Hero);
  await ask('theme-draft-remove', { id: based.draft.id });
  await assert.rejects(ask('theme-draft-start', { brand: { ...brand, colors: { main: 'red' } } }), /color main/);
});
test('people without Studio, and agents in the place of people, are refused', async () => {
  await assert.rejects(ask('theme-drafts', {}, 'visitor'), { status: 403 });
  await assert.rejects(ask('theme-drafts', {}, 'agent'), { status: 403, message: /their own tools/ });
  await assert.rejects(ask('theme-install', { token: 'x' }, 'agent'), { status: 403 });
});
test('an agent writes a theme, corrects a mistake, looks at it and hands it over', async () => {
  assert.match(await use('theme_guide'), /Astro\.props/);
  assert.ok((await use('list_themes')).samples.some((t) => t.from === 'field-notes@1.3.0'));
  const made = await use('start_theme', { name: 'Morning Loaf' });
  assert.deepEqual(made.files, ['sections/Hero.astro', 'theme.json']);
  const [{ text }] = (await use('read_files', { draft: made.draft, paths: ['theme.json'] })).files;
  const json = JSON.parse(text);
  json.sections.BreadOfTheDay = { label: 'Bread of the day', parts: ['heading', 'text'], start: { heading: 'Today: rye' } };
  json.colors.main = '#ffd27a';
  const section = (code) => ({ draft: made.draft, files: [{ path: 'theme.json', text: JSON.stringify(json) }, { path: 'sections/BreadOfTheDay.astro', text: code }] });
  await use('write_files', { ...section('---\nconst { heading } = Astro.props;\n---\n<h2>{heading.nothing.here}</h2>'), revision: 1 });
  assert.match((await use('check_theme', { draft: made.draft })).error, /Bread of the day cannot be drawn[^]*sections\/BreadOfTheDay\.astro/);
  assert.match((await use('hand_over', { draft: made.draft })).error, /cannot be drawn/);
  assert.match((await use('write_files', { ...section('x'), revision: 1 })).error, /The revision is 2 now/);
  await use('write_files', { ...section('---\nconst { heading, level } = Astro.props;\nconst H = `h${level}`;\n---\n<H>{heading}</H>'), revision: 2 });
  const found = await use('check_theme', { draft: made.draft });
  assert.match(found.hardToRead[0], /main on paper has a contrast of 1\.4/);
  assert.match(await use('draw_section', { draft: made.draft, section: 'BreadOfTheDay', props: { level: 1 } }), /<h1>Today: rye<\/h1>/);
  const { address } = await use('preview_theme', { draft: made.draft });
  const page = await fetch(address.replace(/^http:\/\/localhost:\d+/, shown));
  assert.equal(page.status, 200);
  assert.match(page.headers.get('content-security-policy'), /^sandbox; default-src 'none'/);
  const html = await page.text();
  assert.match(html, /Today: rye/);
  const css = /href="(\/site-[^"]+\.css)"/.exec(html)[1];
  assert.equal((await fetch(shown + css)).status, 200);
  assert.match(await use('hand_over', { draft: made.draft, note: 'With the bread of the day' }), /Morning Loaf 1\.0\.0 waits for a person/);
  const [listed] = (await ask('theme-drafts')).drafts;
  assert.deepEqual([listed.agent.name, listed.ready], ['Theme author', 'With the bread of the day']);
  // Another person's agent cannot touch it, and a change means that people have to look again.
  assert.match((await use('read_files', { draft: made.draft }, 'other')).error, /belongs to somebody else/);
  await ask('theme-draft-write', { id: made.draft, revision: 3, files: { 'styles.css': 'p { margin: 0 }' } });
  assert.equal((await ask('theme-drafts')).drafts[0].ready, undefined);
  // No tool installs anything.
  assert.ok(!tools.some((t) => /install|publish|allow/.test(t.name)));
});
test('the tools ask for the token of an active agent that may use them', async () => {
  assert.equal((await rpc('tools/list', {}, { who: '' })).status, 401);
  assert.equal((await rpc('tools/list', {}, { who: 'admin' })).status, 401);
  assert.equal((await rpc('tools/list', {}, { who: 'paused' })).status, 403);
  assert.match((await use('theme_guide', {}, 'narrow')).error, /may not use this tool/);
  assert.equal((await rpc('tools/list', {}, { headers: { Origin: 'https://evil.example' } })).status, 403);
  assert.equal((await fetch(at + '/mcp')).status, 405);
  assert.match((await use('read_files', { draft: 5 })).error, /draft must be of the type string/);
  assert.match((await use('start_theme', {})).error, /needs "name"/);
  assert.match((await use('start_theme', { name: 'x', install: true })).error, /cannot have "install"/);
});
test('both ways to speak MCP work', async () => {
  const found = await rpc('server/discover');
  assert.deepEqual([found.result.resultType, found.result.supportedVersions[0]], ['complete', '2026-07-28']);
  assert.equal((await rpc('tools/list')).result.cacheScope, 'private');
  const old = await rpc('initialize', { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'x', version: '1' } }, { version: '2025-06-18' });
  assert.equal(old.result.protocolVersion, '2025-06-18');
  const list = await rpc('tools/list', {}, { version: '2025-06-18' });
  assert.deepEqual([list.result.tools.length, list.result.resultType], [tools.length, undefined]);
  const wrong = await rpc('tools/list', {}, { version: '1900-01-01' });
  assert.deepEqual([wrong.status, wrong.error.code], [400, -32022]);
  const other = await rpc('tools/call', { name: 'theme_guide' }, { headers: { 'Mcp-Name': 'hand_over' } });
  assert.deepEqual([other.status, other.error.code], [400, -32020]);
  assert.deepEqual([(await rpc('nothing')).status, (await rpc('nothing')).error.code], [404, -32601]);
  assert.equal((await rpc('tools/call', { name: 'nothing' })).error.code, -32602);
});
test('the scope of an agent is read as the CMS reads it', () => {
  assert.ok(matches('themes.*', 'themes.write_files'));
  assert.ok(matches('*', 'themes.write_files'));
  assert.ok(matches('themes.{read_files,check_theme}', 'themes.check_theme'));
  assert.ok(!matches('themes', 'themes.check_theme'));
  assert.ok(!matches('themes.check_theme.more', 'themes.check_theme'));
  assert.ok(may({}, 'themes.x'));
  assert.ok(!may({ allow: ['themes.*'], deny: ['themes.hand_over'] }, 'themes.hand_over'));
});
test('drafts are there again after a restart, and there is room for a limited number', async () => {
  const themes = new Themes(join(dir, 'releases'));
  await themes.init();
  const later = new Drafts(join(dir, 'releases'), themes, () => readFile(new URL('../build-render/field-notes.zip', import.meta.url)));
  await later.init();
  assert.equal(later.list()[0].name, 'Morning Loaf');
  for (let i = later.list().length; i < 20; i++) await later.start({ name: 'Draft ' + i }, { id: 'x', name: 'X' });
  await assert.rejects(later.start({ name: 'One more' }, { id: 'x', name: 'X' }), { status: 409 });
});
