import { execFileSync } from 'node:child_process';
import { statSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';
import assert from 'node:assert/strict';
import { marked } from 'marked';
import { chromium } from 'playwright-core';
import { createClient } from '@contentera/client';

const examples = 'https://github.com/AIBits-team/contentera/blob/main/sdks/js/examples/';
const read = file => readFileSync(file, 'utf8');
const escape = value => String(value).replaceAll('&', '&amp;').replaceAll('<', '&lt;')
  .replaceAll('>', '&gt;').replaceAll('"', '&quot;');
function section(file, start, end) {
  const text = read(file);
  const from = text.indexOf(start);
  const to = text.indexOf(end, from);
  assert(from >= 0 && to > from, 'Missing section in ' + file);
  return text.slice(from, to);
}

function changes() {
  const log = execFileSync('git', ['log', '--first-parent', '-50', '--format=%H %cs %s'], { encoding: 'utf8' });
  return '<h1>Recent changes</h1><p>Up to 50 commits along the first parent of this build.</p>' +
    log.trim().split('\n').map(line => {
      const [sha, date, ...subject] = line.split(' ');
      return `<article><time>${date}</time> · <a href="https://github.com/AIBits-team/contentera/commit/${sha}">${sha.slice(0, 9)}</a>
        <p>${escape(subject.join(' '))}</p></article>`;
    }).join('');
}

function reference(spec) {
  assert(spec.paths['/items/articles']?.get, 'Missing sample collection');
  const rows = [];
  for (const [path, methods] of Object.entries(spec.paths).sort(([a], [b]) => a.localeCompare(b))) {
    for (const [method, op] of Object.entries(methods)) {
      if (!op.responses) continue;
      rows.push(`<details><summary><b>${method.toUpperCase()}</b> ${escape(path)}</summary>
        <p>${escape(op.summary ?? op.description ?? '')}</p>
        <pre>${escape(JSON.stringify(op, null, 2))}</pre></details>`);
    }
  }
  return `<h1>REST reference</h1><p>OpenAPI ${escape(spec.openapi)} · ${rows.length} operations.
    This sample includes an articles collection. Retrieve <code>/openapi.json</code>
    with an authorized account for your own schema.</p>
    <p><a href="openapi.json">Download sample definitions and schemas</a></p>
    <label>Filter by method or path <input type="search" placeholder="/items/articles"></label>
    <script>
      document.querySelector('input').addEventListener('input', event => {
        const query = event.target.value.trim().toLowerCase();
        for (const row of document.querySelectorAll('details')) {
          row.hidden = !row.querySelector('summary').textContent.toLowerCase().includes(query);
        }
      });
    </script>${rows.join('')}`;
}

export async function buildDocs(url, credentials) {
  const admin = createClient({ url });
  await admin.auth.login(credentials);
  await admin.request('POST', '/schema/collections', {
    body: { name: 'articles', workflow: 'draft_publish', fields: [{ name: 'title', type: 'string', nullable: false }] }
  });
  const spec = await admin.request('GET', '/openapi.json');
  const quick = section('../../README.md', '## Quickstart', '### Development from source');
  const sdk = section('README.md', '## Framework bindings', '## Client');
  const pages = [
    ['index', 'Quickstart', marked.parse(quick.slice(1))],
    ['sdk', 'Web SDK', marked.parse(sdk.slice(1).replaceAll('](examples/',
      '](' + examples))],
    ['api', 'API', reference(spec)],
    ['upgrade', 'Upgrade', marked.parse(read('guides/upgrade.md'))],
    ['changelog', 'Changes', changes()]
  ];
  mkdirSync('site', { recursive: true });
  writeFileSync('site/openapi.json', JSON.stringify(spec, null, 2));
  for (const [id, name, content] of pages) {
    const nav = pages.map(([slug, label]) =>
      `<a href="${slug}.html" ${id === slug ? 'aria-current="page"' : ''}>${label}</a>`).join('');
    assert(!content.includes(credentials.password), 'Unexpected server credential');
    writeFileSync('site/' + id + '.html', `<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width">
<title>${name} · Contentera</title><style>${read('guides/site.css')}</style></head>
<body><header>Contentera <small>Developer guide · Pre-alpha</small></header>
<nav>${nav}</nav><main>${content}</main></body></html>`);
  }
  await check(pages.map(([id]) => id + '.html'));
}

async function check(files) {
  const browser = await chromium.launch({ executablePath: process.env.CHROME_PATH || '/usr/bin/google-chrome' });
  try {
    const page = await browser.newPage();
    const base = pathToFileURL('site/');
    const anchors = new Map();
    const links = [];
    for (const file of files) {
      const url = new URL(file, base);
      await page.goto(url.href);
      assert.equal(await page.locator('h1').count(), 1, file);
      if (file === 'api.html') {
        await page.getByRole('searchbox').fill('GET /items/articles');
        assert(await page.locator('details:visible summary').count() > 0);
        assert(await page.locator('details[hidden]').count() > 0);
      }
      anchors.set(url.pathname, await page.locator('[id]').evaluateAll(nodes => nodes.map(n => n.id)));
      links.push(...await page.locator('a').evaluateAll(nodes => nodes.map(n => n.href)));
    }
    anchors.set(new URL('openapi.json', base).pathname, []);
    for (const href of links) {
      const url = new URL(href);
      if (href.startsWith(examples)) {
        const path = href.slice(examples.length);
        assert(!path.includes('..') && statSync('examples/' + path).isFile(), href);
      }
      assert(!href.includes('/contentera-plan'), 'Private link in public guide');
      if (['http:', 'https:'].includes(url.protocol)) continue;
      assert(url.protocol === 'file:' && anchors.has(url.pathname), href);
      if (url.hash) assert(anchors.get(url.pathname).includes(decodeURIComponent(url.hash.slice(1))), href);
    }
    console.log('Checked', files.length, 'pages and', links.length, 'links');
  } finally {
    await browser.close();
  }
}
