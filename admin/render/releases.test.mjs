import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { mkdtemp, readdir, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { once } from 'node:events';
import {
  boxStyles,
  plan,
  compile,
  fontsOf,
  initialIcon,
  listing,
  parseSite,
  signature,
  starter,
  upgrade,
  withoutOutside
} from '../build-render/compiler.js';
import { policyFor } from './policy.mjs';
import { whole } from './testing.mjs';
import { fontAssets, ownFonts } from './fonts.mjs';
import { describe as describeFont, unpack } from './library.mjs';
import { gzipSync } from 'node:zlib';
import { assetName, icon, pick, previewAssets, responsive, social } from './images.mjs';
import { LocalTarget } from './target.mjs';
test('server output shares layout, escapes copy and skips static runtime', () => {
  const site = starter();
  site.pages[0].blocks[0].heading = '<b>travel</b>';
  const { files } = compile(plan(site), { images: {}, stories: [] }, 'runtime.mjs');
  assert.match(files['/'], /&lt;b>/);
  assert.match(files['/'], /href="\/guides"/);
  assert.doesNotMatch(files['/'], /<script|Loading stories/);
  site.pages[0].blocks[0].kind = 'Contact';
  // A form checks and sends its answers with the small script alone.
  const asks = compile(plan(site), { images: {}, stories: [], forms: { site: 'walks' } }, 'runtime.mjs', {}, 'small.js').files['/'];
  assert.match(asks, new RegExp('<form[^>]* data-post="/_forms/walks/' + site.pages[0].id + '-0"'));
  assert.match(asks, /small\.js/);
  assert.doesNotMatch(asks, /runtime\.mjs/);
});
test('the redesign ships landmarks, only its own fonts and theme colors, and earlier sites stay as they were', async () => {
  const dir = new URL('../build-render/fonts/', import.meta.url);
  const faces = JSON.parse(await readFile(new URL('faces.json', dir), 'utf8'));
  const build = (site) => whole(compile(plan(site), { images: {}, stories: [] }, 'runtime.mjs', faces));
  const site = starter();
  const old = build(site);
  assert.match(old['/'], /<body><main id="site">/);
  assert.doesNotMatch(old['/'], /@font-face|class="band/);
  assert.deepEqual(await fontAssets(Object.values(old), dir), {});
  const next = upgrade(site, 'Kyoto');
  next.theme.font = 'Lora';
  next.theme.body = 'Inter';
  next.pages[0].blocks[1].buttons = [{ label: 'Write', kind: 'email', to: 'hi@example.org' }];
  const fresh = build(next);
  for (const html of Object.values(fresh))
    for (const tag of ['<main', '<h1', 'role="banner"', 'role="contentinfo"'])
      assert.equal(html.split(tag).length, 2, tag);
  assert.match(fresh['/'], /href="mailto:hi@example.org"/);
  assert.doesNotMatch(fresh['/'], /<script/);
  const names = [...fresh['/'].matchAll(/font-family: '([^']+) Variable'/g)].map((m) => m[1]);
  assert.deepEqual([...new Set(names)].sort(), ['Inter', 'Lora']);
  const fonts = await fontAssets(Object.values(fresh), dir);
  assert.ok(Object.keys(fonts).includes('font-licenses.txt'));
  const asset = 'studio-' + 'a'.repeat(64) + '.mjs';
  const release = { files: fresh, fonts, asset, runtime: '', digest: 'x' };
  const written = publicFiles(release);
  for (const [, name] of fresh['/'].matchAll(/url\('\/([^']+)'\)/g))
    assert.equal(written.get(name).subarray(0, 4).toString(), 'wOF2');
  assert.throws(() => publicFiles({ ...release, fonts: { '../x.woff2': '' } }));
});
test('slides, players and flash banners need only the small script', () => {
  const site = upgrade(starter(), 'Kyoto');
  const [home, guides, story, letters, thanks] = site.pages;
  const last = (page) => page.blocks[page.blocks.length - 2];
  Object.assign(last(home), {
    kind: 'Carousel',
    settings: { entries: [{ label: 'One', detail: '', url: '', image: '' }], autoplay: true }
  });
  Object.assign(last(guides), {
    kind: 'YouTube',
    settings: { url: 'https://youtu.be/dQw4w9WgXcQ' }
  });
  Object.assign(last(story), { kind: 'Flash banner', settings: { until: '2020-01-01T00:00:00Z' } });
  Object.assign(last(thanks), { kind: 'Tabs', settings: { entries: [] } });
  Object.assign(letters.blocks[1], { settings: { override: true, variant: 'reverse' }, color: '#123456' });
  const { files, sheets } = compile(plan(site), { images: {}, stories: [] }, 'runtime.mjs', {}, 'small.js');
  for (const page of [home, guides, story]) {
    assert.match(files[page.path], /src="\/small\.js"/);
    assert.doesNotMatch(files[page.path], /runtime\.mjs/);
  }
  assert.doesNotMatch(files[guides.path], /<iframe|youtube-nocookie/);
  assert.match(files[story.path], /<aside[^>]* hidden/);
  assert.match(files[story.path], /<\/aside><script src="\/small\.js">/);
  assert.match(files[thanks.path], /runtime\.mjs/);
  assert.doesNotMatch(files[letters.path], /<script/);
  // A widget keeps its own background in the new design.
  const [name] = Object.entries(sheets).map(([, css]) => /\.(e-\w+)\{background:#123456;/.exec(css)?.[1]).filter(Boolean);
  assert.match(files[letters.path], new RegExp('<section[^>]* ' + name + '"'));
});
test('animated pages stay readable without scripts and decide conditions while loading', () => {
  const site = upgrade(starter(), 'Kyoto');
  const [home, guides, story] = site.pages;
  const move = { effect: 'slide', when: 'view', repeat: 'once' };
  const [first, second] = home.blocks.slice(1);
  first.motions = [{ ...move, when: 'load' }];
  second.motions = [move];
  guides.blocks[1].show = { on: ['Phone'], campaign: 'winter' };
  story.blocks[1].motions = [{ ...move, when: 'hover' }];
  const build = (doc) => compile(plan(doc), { images: {}, stories: [] }, 'runtime.mjs', {}, 'small.js').files;
  const files = build(site);
  const { sheets } = compile(plan(site), { images: {}, stories: [] }, 'runtime.mjs');
  // Only a running script hides an element that will appear.
  assert.match(sheets[/site-\w+\.css/.exec(files[home.path])[0]], /html\[data-starting\] \[data-enter\]\{opacity:0\}/);
  assert.doesNotMatch(files[home.path], /<html[^>]*data-(starting|visits)/);
  assert.equal(files[home.path].match(/ data-enter/g).length, 2);
  assert.equal(files[home.path].match(/src="\/small\.js"/g).length, 1);
  assert.match(files[home.path], /<section[^>]* data-enter[^>]*><script src="\/small\.js">/);
  assert.match(files[guides.path], /<section[^>]* data-show="[^"]*winter[^"]*"[^>]*><script src="\/small\.js">/);
  assert.match(files[story.path], /<\/div><script src="\/small\.js"><\/script><\/body>/);
  assert.doesNotMatch(files[site.pages[3].path], /<script/);
  // The marker for returning visitors has to be set on every page.
  const visits = build({ ...site, visits: true });
  assert.match(visits[site.pages[3].path], /<html[^>]* data-visits>.*small\.js/s);
});
test('the next widgets work without scripts and contact nobody by themselves', () => {
  const site = upgrade(starter(), 'Kyoto');
  const [home, guides, story] = site.pages;
  const entries = [
    { label: 'One', detail: 'yes', url: '', image: 'one' },
    { label: 'Two', detail: 'no', url: '', image: '' }
  ];
  Object.assign(home.blocks[1], { nodeId: 'find-us', kind: 'Map', heading: 'Find us', settings: { place: '35.0116, 135.7681' } });
  Object.assign(home.blocks[2], { kind: 'Section menu', settings: {} });
  Object.assign(guides.blocks[1], { kind: 'Popup', settings: { wait: 5 } });
  Object.assign(guides.blocks[2], { kind: 'Vimeo', settings: { url: 'https://vimeo.com/76979871' } });
  Object.assign(story.blocks[1], { kind: 'Gallery', settings: { zoom: true, entries } });
  Object.assign(story.blocks[2], { kind: 'Before and after', settings: { entries } });
  const images = { one: { src: '/one.jpg', alt: 'One' } };
  const { files } = compile(plan(site), { images, stories: [] }, 'runtime.mjs', {}, 'small.js');
  for (const page of [home, guides, story]) {
    assert.match(files[page.path], /src="\/small\.js"/);
    assert.doesNotMatch(files[page.path], /runtime\.mjs|<iframe/);
  }
  assert.match(files[home.path], /href="https:\/\/www\.openstreetmap\.org\//);
  assert.match(files[home.path], new RegExp('href="#' + home.blocks[1].nodeId + '"'));
  assert.match(files[home.path], new RegExp(' id="' + home.blocks[1].nodeId + '"'));
  assert.match(files[guides.path], /<dialog(?![^>]* open)[^>]* data-popup[^>]* data-wait="5"/);
  assert.match(files[guides.path], /href="https:\/\/vimeo\.com\/76979871"/);
  assert.match(files[story.path], /<a[^>]*href="\/one\.jpg"[^>]*data-full/);
  assert.match(files[story.path], /<input type="range"/);
});
test('connected services wait for the visitor, and other websites stay as they were', () => {
  const site = upgrade(starter(), 'Kyoto');
  const build = (doc) => compile(plan(doc), { images: {}, stories: [] }, 'runtime.mjs', {}, 'small.js', 'ask.js').files;
  const before = build(site);
  assert.doesNotMatch(Object.values(before).join(), /ask\.js|data-cookies|google-site/);
  site.connections = { gtm: 'GTM-ABC1234', meta: '123456789012345', search: 'a'.repeat(43) };
  site.banner = { title: 'Cookies & <b>you</b>', privacy: site.pages[1].id };
  const files = build(site);
  for (const html of Object.values(files)) {
    assert.match(html, /<script defer src="\/ask\.js" data-services="\{&quot;gtm&quot;:&quot;GTM-ABC1234&quot;,&quot;meta&quot;:&quot;123456789012345&quot;\}">/);
    // Nothing on the page contacts a service. Only the script does, after the visitor's choice.
    assert.doesNotMatch(html, /googletagmanager|facebook\.net/);
    assert.match(html, /<body>.*data-cookies-banner="" hidden.*id="site".*data-cookies-again="" hidden/s);
    assert.match(html, /Cookies &amp; &lt;b>you&lt;\/b>/);
  }
  assert.match(files['/'], new RegExp('href="' + site.pages[1].path + '"[^>]*>' + site.pages[1].name + '</a>'));
  assert.match(files['/'], /name="google-site-verification" content="a{43}"/);
  assert.doesNotMatch(files['/guides'], /google-site-verification/);
  site.banner.own = true;
  assert.doesNotMatch(build(site)['/'], /data-cookies/);
  const plain = build(withoutOutside(site));
  assert.match(plain['/'], /google-site-verification/);
  assert.equal(plain['/guides'], before['/guides']);
});
test('only connected services may load code on the local website', () => {
  assert.match(policyFor([]), /script-src 'self'; /);
  assert.match(policyFor([]), /form-action 'none'/);
  const pixel = policyFor(['meta']);
  assert.match(pixel, /script-src 'self' https:\/\/connect\.facebook\.net;/);
  assert.match(pixel, /default-src 'none'; .*form-action https:\/\/www\.facebook\.com;/);
  assert.match(policyFor(['meta', 'gtm']), /script-src 'self' .*'unsafe-inline' 'unsafe-eval' https:/);
});
test('each page has its own CSS file and no inline styles', () => {
  const site = upgrade(starter(), 'Kyoto');
  const [home, guides] = site.pages;
  Object.assign(guides.blocks[1], { kind: 'Tabs', settings: { entries: [{ label: 'One', detail: '', url: '', image: '' }] } });
  const { files, sheets } = compile(plan(site), { images: {}, stories: [] }, 'runtime.mjs');
  const sheet = (page) => sheets[/site-[a-f0-9]{16}\.css/.exec(files[page.path])[0]];
  for (const html of Object.values(files)) assert.doesNotMatch(html, /\sstyle=|<style/);
  assert.equal(Object.keys(sheets).length, new Set(Object.values(files).map((f) => /site-\w+\.css/.exec(f)[0])).size);
  // Only the classes on the page, and the start values of Tailwind only for them.
  assert.doesNotMatch(sheet(home), /aspect-square|--tw-backdrop/);
  assert.match(sheet(home), /\.site\\:grid\{display:grid\}/);
  // Tabs change in the browser, so the file holds what they can become.
  assert.match(sheet(guides), /aspect-square/);
  // The owner's values come last, and only the ones of this page.
  assert.match(sheet(home), /\.e-\w+\{[^}]*--accent:/);
  assert.ok(sheet(home).lastIndexOf('.site\\:') < sheet(home).indexOf('.e-'));
});
test('styles are allowed from files, in closed boxes and in earlier versions', () => {
  const style = (...args) => /style-src ([^;]*)/.exec(policyFor(...args))[1];
  assert.equal(style([]), "'self'");
  assert.equal(style([], [], [], null), "'self' 'unsafe-inline'");
  const site = starter();
  Object.assign(site.pages[0].blocks[0], { kind: 'HTML and CSS', text: '<style>p{color:red}</style><p>Hi</p>' });
  const boxes = boxStyles(parseSite(site));
  assert.equal(boxes.length, 2);
  assert.equal(boxes[1], 'p{color:red}');
  assert.match(style([], [], [], boxes), /^'self' 'sha256-[^ ]+' 'sha256-[^ ]+'$/);
  // Tag Manager adds its own styles, and a digest would switch that off.
  assert.equal(style(['gtm'], [], [], boxes), "'self' 'unsafe-inline' https:");
});
test('added fonts ship with the pages that use them, and damaged ones stop the build', async () => {
  const site = upgrade(starter(), 'Kyoto');
  const files = [{ id: 'one', weight: '100 900' }];
  site.theme = {
    ...site.theme,
    font: 'Inter Tight',
    fonts: [
      { name: 'Inter Tight', kind: 'sans-serif', files, fallback: 'Lora' },
      { name: 'Unused', kind: 'serif', files: [{ id: 'two', weight: '400' }] }
    ],
    text: { title: { weight: 300, size: 64, phone: 36 } }
  };
  const tree = plan(site);
  const names = new Set(tree.pages.flatMap((p) => fontsOf(p.props)));
  assert.ok(names.has('Inter Tight') && names.has('Lora') && !names.has('Unused'));
  const data = Buffer.from('wOF2 and the rest').toString('base64');
  const asked = [];
  const own = await ownFonts(site.theme.fonts, names, async (id) => {
    asked.push(id);
    return { licence: 'OFL', parts: [{ data, range: 'U+0000-00FF,U+0131' }, { data }] };
  });
  assert.deepEqual(asked, ['one']);
  const [file] = Object.keys(own.files);
  assert.match(file, assetName);
  const html = whole(compile(tree, { images: {}, stories: [] }, 'runtime.mjs', own.faces))['/'];
  assert.match(html, /@font-face\{font-family:'Inter Tight';[^}]*font-weight:100 900;[^}]*unicode-range:U\+0000-00FF,U\+0131\}/);
  assert.match(html, /--display:\s*'Inter Tight', 'Lora Variable', serif/);
  assert.match(html, /--title-weight:\s*300;\s*--title-large:\s*64px/);
  const assets = await fontAssets([html], new URL('../build-render/fonts/', import.meta.url), own);
  assert.equal(assets[file], data);
  assert.match(Buffer.from(assets['font-licenses.txt'], 'base64').toString(), /Inter Tight\n\nOFL/);
  for (const part of [{ data: 'PHNjcmlwdD4=' }, { data, range: "U+0;}</style>" }])
    await assert.rejects(ownFonts(site.theme.fonts, names, async () => ({ parts: [part] })), /damaged/);
});
test('the font library reads a package without trusting its shape', () => {
  const entry = (name, text) => {
    const head = Buffer.alloc(512);
    head.write('package/' + name, 0);
    head.write(Buffer.byteLength(text).toString(8).padStart(11, '0'), 124);
    head.write('0', 156);
    return Buffer.concat([head, Buffer.from(text), Buffer.alloc((512 - (Buffer.byteLength(text) % 512)) % 512)]);
  };
  const about = { family: 'Test Sans', weights: [400, 900], category: 'handwriting' };
  const pack = (extra) =>
    unpack(
      gzipSync(
        Buffer.concat([
          entry('metadata.json', JSON.stringify(about)),
          entry('unicode.json', JSON.stringify({ latin: 'U+0000-00FF' })),
          ...extra,
          Buffer.alloc(1024)
        ])
      )
    );
  const font = describeFont(pack([entry('LICENSE', 'Free'), entry('files/test-latin-400-normal.woff2', 'abc')]), 'test', false);
  assert.deepEqual(font, {
    name: 'Test Sans',
    kind: 'cursive',
    vietnamese: false,
    licence: 'Free',
    files: [{ weight: '400', parts: [{ range: 'U+0000-00FF', data: 'YWJj' }] }]
  });
  assert.throws(() => describeFont(pack([]), 'test', false), /no usable files/);
});
test('drawings move as images, without scripts', () => {
  const site = upgrade(starter(), 'Kyoto');
  const [home] = site.pages;
  Object.assign(home.blocks[1], {
    kind: 'Animated drawing',
    heading: 'Sunrise over "Kyoto"',
    text: '<svg viewBox="0 0 9 9"><style>.sun{animation:rise 2s}@keyframes rise{from{opacity:0}}</style><path class="sun" d="M0 0h9v9z"/></svg>'
  });
  const page = compile(plan(site), { images: {}, stories: [] }, 'runtime.mjs', {}, 'small.js').files[home.path];
  const [, source, alt] = page.match(/<img[^>]* src="data:image\/svg\+xml,([^"]*)"[^>]* alt="([^"]*)"/);
  assert.match(decodeURIComponent(source), /^<svg xmlns=.*@keyframes.*prefers-reduced-motion.*<\/svg>$/);
  assert.match(page, /<picture[^>]*><source media="\(prefers-reduced-motion: reduce\)" srcset="data:image\/svg\+xml,/);
  assert.equal(alt, 'Sunrise over &quot;Kyoto&quot;');
  assert.doesNotMatch(page, /<iframe|runtime\.mjs|@keyframes rise/);
});
test('interactive pages only hydrate their own media and stories', () => {
  const site = starter();
  site.pages[4].blocks[0].kind = 'Modal';
  site.pages[0].blocks[0].image = 'cover';
  const { files } = compile(
    plan(site),
    {
      images: { cover: { src: 'only-on-home', alt: 'test' } },
      stories: [{ title: 'only-in-feed', summary: 'test' }]
    },
    'runtime.mjs'
  );
  assert.match(files['/thanks'], /contentera-data/);
  assert.doesNotMatch(files['/thanks'], /only-on-home|only-in-feed/);
  assert.match(files['/'], /only-on-home/);
});
test('private render, publication checks, activation, stale builds, recovery and rollback', async (t) => {
  const dir = await mkdtemp(join(tmpdir(), 'contentera-tests-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const site = starter(),
    item = { name: 'Walks', status: 'draft', document: site, updated_at: '1' };
  let story = 'Original CMS story',
    closed = false;
  const photo =
    'data:image/png;base64,' +
    (
      await sharp({ create: { width: 1200, height: 800, channels: 3, background: 'teal' } }).png().toBuffer()
    ).toString('base64');
  const brand = Buffer.from('OTTO and the rest').toString('base64');
  const answered = [];
  const api = createServer((req, res) => {
    if (req.method === 'POST' && req.url === '/items/contact_answers') {
      // The answer is written as a visitor, never with somebody's sign-in.
      assert.equal(req.headers.authorization, undefined);
      let text = '';
      req.on('data', (part) => (text += part));
      return req.on('end', () => {
        answered.push(JSON.parse(text));
        res.writeHead(201);
        res.end('{"data":{}}');
      });
    }
    if (req.url.startsWith('/items/articles?')) {
      assert.equal(req.headers.authorization, undefined);
      if (closed) {
        res.writeHead(401);
        return res.end();
      }
      return res.end(JSON.stringify({ data: [{ title: story, summary: 'Public only' }] }));
    }
    if (req.url.startsWith('/items/studio_media/'))
      return res.end(JSON.stringify({ data: { picture: photo, alt: 'Temple' } }));
    if (req.url === '/items/studio_fonts/brand') {
      assert.equal(req.headers.authorization, undefined);
      return res.end(JSON.stringify({ data: { licence: null, parts: [{ data: brand }] } }));
    }
    const admin = req.headers.authorization === 'Bearer admin';
    if (!admin && req.headers.authorization !== 'Bearer viewer') {
      res.writeHead(401);
      return res.end();
    }
    if (req.url.endsWith('/publish')) {
      res.writeHead(204);
      return res.end();
    }
    res.end(
      JSON.stringify({ data: req.url === '/users/me' ? { id: 'owner', first_name: 'Ada', app_access: true, admin } : item })
    );
  }).listen(0, '127.0.0.1');
  await once(api, 'listening');
  process.env.CMS_URL = 'http://127.0.0.1:' + api.address().port;
  process.env.RELEASE_DIR = dir;
  process.env.LIVE_PORT = process.env.CONTROL_PORT = '0';
  const { live, control } = await import('./server.mjs');
  t.after(() => {
    for (const s of [api, live, control]) {
      s.close();
      s.closeAllConnections();
    }
  });
  const url = 'http://127.0.0.1:' + live.address().port;
  const send = (action, body = {}, token = 'admin') =>
    fetch('http://127.0.0.1:' + control.address().port + '/' + action, {
      method: 'POST',
      headers: {
        Origin: 'http://localhost:8081',
        Authorization: token ? 'Bearer ' + token : '',
        'Content-Type': 'application/json'
      },
      body: JSON.stringify({ id: 'example', ...body })
    });
  const request = async (...args) => {
    const r = await send(...args);
    const data = await r.json();
    assert.equal(r.status, 200, JSON.stringify(data).slice(0, 160));
    return data;
  };
  assert.match(await (await fetch(url + '/robots.txt')).text(), /User-agent: \*/);
  assert.match((await fetch(url)).headers.get("content-security-policy"), /connect-src .self.;/);
  assert.match((await fetch(url)).headers.get('content-security-policy'), /style-src 'self';/);
  const css = await fetch(url + '/' + /site-[a-f0-9]{16}\.css/.exec(await (await fetch(url)).text())[0]);
  assert.match(css.headers.get('content-type'), /^text\/css/);
  assert.match(css.headers.get('cache-control'), /immutable/);
  assert.equal(css.headers.get('content-encoding'), 'gzip');
  const plain = await fetch(url, { headers: { 'accept-encoding': 'gzip;q=0, *;q=1' } });
  assert.equal(plain.headers.get('content-encoding'), null);
  const zipped = await fetch(url, { headers: { 'accept-encoding': 'gzip' } });
  assert.equal(zipped.headers.get('content-encoding'), 'gzip');
  assert.equal(await zipped.text(), await plain.text());
  assert.ok(Number(zipped.headers.get('content-length')) < Number(plain.headers.get('content-length')));
  const tag = plain.headers.get('etag');
  assert.equal((await fetch(url, { headers: { 'if-none-match': tag } })).status, 304);
  const styled = upgrade(starter(), 'Walks');
  styled.theme = {
    ...styled.theme,
    font: 'Brand',
    fonts: [{ name: 'Brand', kind: 'serif', files: [{ id: 'brand', weight: '400' }] }]
  };
  const lettered = await request('preview', { document: styled, path: '/guides' });
  const [sheet] = lettered.html.match(/site-[a-f0-9]{16}\.css/);
  const [otf] = Buffer.from(lettered.assets[sheet], 'base64').toString().match(/font-[a-f0-9]{16}\.otf/);
  assert.equal(lettered.assets[otf], brand);
  // Nobody can point the download at another package.
  assert.equal((await send('font', { options: { font: '../evil' } })).status, 400);
  assert.equal((await send('font', { options: { font: 'inter-tight' } }, '')).status, 401);
  const draft = starter();
  draft.pages[0].blocks[0].heading = 'Private only';
  assert.equal((await send('preview', {}, '')).status, 401);
  assert.equal((await send('review', {}, 'viewer')).status, 403);
  assert.equal((await send('review')).status, 409);
  draft.pages[4].blocks[0].image = 'not-available-on-other-route';
  const preview = await send('preview', { document: draft, path: '/' }, 'viewer');
  assert.match(preview.headers.get('cache-control'), /no-store/);
  assert.match((await preview.json()).html, /Private only/);
  assert.equal((await fetch(url + '/preview')).status, 404);
  assert.doesNotMatch(await (await fetch(url)).text(), /Private only/);
  // The check builds every page of the draft and names the content that visitors cannot read.
  closed = true;
  const blocked = await send('check', { document: site }, 'viewer');
  assert.equal(blocked.status, 422);
  assert.match((await blocked.json()).error, /Visitors cannot read articles\./);
  closed = false;
  const checked = await send('check', { document: site }, 'viewer');
  assert.deepEqual(Object.keys((await checked.json()).files), site.pages.map((p) => p.path));
  assert.equal((await send('history', {}, 'viewer')).status, 403);
  item.status = 'published';
  site.seo = { url: 'https://example.com' };
  site.pages[0].blocks.find((b) => b.kind === 'Hero').image = 'cover';
  const review = await request('review');
  assert.match(review.files['/'], /srcset="\/img-/);
  assert.doesNotMatch(review.files['/'], /src="data:/);
  assert.equal(
    (await send('export', { active: review.active, digest: review.digest }, 'viewer')).status,
    403
  );
  const zip = await send('export', { active: review.active, digest: review.digest });
  assert.equal(zip.headers.get('content-type'), 'application/zip');
  const entries = unzipSync(new Uint8Array(await zip.arrayBuffer()));
  assert.equal(Buffer.from(entries['index.html']).toString(), review.files['/']);
  assert.equal((await fetch(url)).headers.get('x-contentera-release'), 'sample');
  const staged = await request('stage', { active: review.active, digest: review.digest });
  assert.equal(staged.active, 'sample');
  const reboot = new LocalTarget(dir);
  await reboot.init();
  assert.equal(reboot.current, null);
  const saved = await send('export', { release: staged.history[0].id });
  assert.equal(saved.status, 200);
  await request('review');
  const first = await request('deploy', { active: review.active, digest: review.digest, document: draft });
  assert.equal(await (await fetch(url)).text(), review.files['/']);
  for (const [, name] of review.files['/'].matchAll(/["\s](\/(?:img|icon)-[a-f0-9]{16}\.\w+)/g)) {
    const picture = await fetch(url + name);
    assert.equal(picture.status, 200, name);
    assert.match(picture.headers.get('content-type'), /^image\//);
    assert.match(picture.headers.get('cache-control'), /immutable/);
  }
  assert.match(await (await fetch(url + '/sitemap.xml')).text(), /example\.com\/guides/);
  const lost = await fetch(url + '/nowhere');
  assert.equal(lost.status, 404);
  assert.match(await lost.text(), /Page not found/);
  assert.equal((await fetch(url + '/img-0000000000000000.webp')).status, 404);
  assert.equal((await send('deploy', { active: 'sample', digest: review.digest })).status, 409);
  site.pages[0].blocks[0].heading = 'Next revision';
  assert.equal((await send('deploy', { active: first.active, digest: review.digest })).status, 409);
  const second = await request('review');
  const activated = await request('deploy', { active: second.active, digest: second.digest });
  assert.match(await (await fetch(url, { headers: { 'if-none-match': tag } })).text(), /Next revision/);
  assert.deepEqual(
    activated.history.map((r) => [r.number, r.by]),
    [2, 1, 1].map((n) => [n, 'Ada'])
  );
  assert.equal(activated.live.number, 2);
  assert.equal(activated.live.document.pages[0].blocks[0].heading, 'Next revision');
  const back = await request('rollback', { release: first.active, active: activated.active });
  // Going back shows version 1 again. It does not make a version 3.
  assert.equal(back.live.number, 1);
  assert.equal(back.history.length, 4);
  const elsewhere = await request('history', { id: 'another' });
  assert.deepEqual([elsewhere.live, elsewhere.other, elsewhere.history], [null, 'Walks', []]);
  /** Custom code: the review, its places, the test page, and turning it off while the draft has other changes. */
  async function customCode() {
    site.code = [
      { id: 'chat', name: 'Chat', code: '<script>chat()</script>', place: 'end', needs: 'marketing' },
      { id: 'look', name: 'Look', code: '<meta name="look" content="1">', place: 'head', needs: 'necessary', pages: [site.pages[1].id] },
      { id: 'gone', name: 'Gone', code: '<script>gone()</script>', place: 'end', needs: 'necessary', off: true }
    ];
    const seen = await request('review');
    const given = { active: seen.active, digest: seen.digest };
    assert.equal((await send('deploy', { ...given, options: { outside: [] } })).status, 409);
    const put = await request('deploy', { ...given, options: { outside: signature(parseSite(site)) } });
    assert.deepEqual(put.signIn, []);
    const home = await fetch(url);
    assert.match(home.headers.get('content-security-policy'), /connect-src [^;]*wss:.*; script-src [^;]*https:/);
    const html = await home.text();
    assert.match(html, /<template data-wait="marketing"><script>chat\(\)<\/script><\/template><\/body>/);
    assert.match(html, /data-cookies-banner/);
    assert.doesNotMatch(html, /gone\(|name="look"|data-test|data-code/);
    assert.match(await (await fetch(url + '/guides')).text(), /<meta name="look" content="1">\n?<\/head>/);
    // The test page opens only inside Studio and never becomes part of the website.
    const { key } = await request('test', { document: site });
    const frame = (path, dest = 'iframe') => fetch(url + '/_test/' + key + path, { headers: { 'sec-fetch-dest': dest } });
    assert.equal((await frame('/', 'document')).status, 404);
    const shown = await frame('/');
    assert.equal(shown.headers.get('cache-control'), 'no-store');
    assert.match(shown.headers.get('content-security-policy'), /frame-ancestors http:\/\/localhost:/);
    const page = await shown.text();
    assert.match(page, new RegExp('data-test="' + key + '"'));
    assert.match(page, /<script data-code="chat:1:\d+">/);
    const [, first] = page.match(/<script src="(\/site-[a-f0-9]{16}\.js)"><\/script>/);
    assert.equal((await fetch(url + first)).status, 200);
    assert.equal(await (await fetch(url)).text(), html);
    // Off: the live version stays, without its code. The unpublished heading does not go live.
    const heading = site.pages[0].blocks[0].heading;
    site.pages[0].blocks[0].heading = 'Not ready yet';
    assert.equal((await send('quiet', { release: 'nope', active: put.active })).status, 404);
    const off = await request('quiet', { release: put.live.id, active: put.active });
    assert.equal(off.live.document.code, undefined);
    const calm = await fetch(url);
    assert.match(calm.headers.get('content-security-policy'), /script-src 'self'; /);
    const plain = await calm.text();
    assert.ok(plain.includes(heading));
    assert.doesNotMatch(plain, /chat\(|data-cookies|Not ready yet/);
    site.pages[0].blocks[0].heading = heading;
    delete site.code;
  }
  async function elementCode() {
    const [first] = site.pages[0].blocks;
    const extra = {
      kind: 'Code', heading: 'Walk prices', text: '', color: '#ffffff', image: '', nodeId: 'prices',
      code: { html: '<p class="p-4">9,000 yen</p>', js: 'const price = 9000;', needs: 'necessary' }
    };
    const own = { ...first, nodeId: 'top', code: { js: 'element.dataset.on = 1', on: 'load', needs: 'necessary', tailwind: 'p-11 nope' } };
    const before = site.pages[0];
    site.pages[0] = { ...before, blocks: [own, ...before.blocks.slice(1), extra], grids: [...before.grids, { spans: [12], counts: [1], gap: 16 }] };
    // A mistake stops publishing, but not the test page.
    own.code.js = 'element.remove(;';
    const wrong = await send('review');
    assert.equal(wrong.status, 422);
    assert.match((await wrong.json()).error, /The JavaScript of .* on .* has a mistake\. Line 1: /);
    assert.ok((await request('test', { document: site })).key);
    own.code.js = 'element.dataset.on = 1';
    const seen = await request('review');
    assert.ok(seen.warnings.some((w) => w.includes('Tailwind does not know nope.')));
    const put = await request('deploy', { active: seen.active, digest: seen.digest, options: { outside: signature(parseSite(site)) } });
    const html = await (await fetch(url)).text();
    assert.match(html, /\(window\.elementCode\?\?=\[\]\)\.push\(\["top","load"/);
    const [name] = html.match(/box-[a-f0-9]{16}\.html/);
    const box = await fetch(url + '/' + name);
    assert.match(box.headers.get('content-security-policy'), /^sandbox allow-scripts(?!.*allow-same-origin)/);
    const inside = await box.text();
    const look = await fetch(url + '/' + inside.match(/site-[a-f0-9]{16}\.css/)[0]);
    assert.match(await look.text(), /\.p-4/);
    const calm = await request('quiet', { release: put.live.id, active: put.active });
    const plain = await (await fetch(url)).text();
    assert.doesNotMatch(plain, /elementCode|box-[a-f0-9]{16}/);
    assert.equal(calm.live.document.pages[0].blocks[0].code.tailwind, 'p-11 nope');
    site.pages[0] = before;
  }
  const target = new LocalTarget(dir);
  await target.init();
  assert.equal(target.current.files['/'], review.files['/']);
  assert.equal(await (await fetch(url + '/guides')).text(), review.files['/guides']);
  const dynamic = await request('review');
  await request('deploy-live', { active: dynamic.active, digest: dynamic.digest });
  story = 'Updated CMS story';
  const refreshed = await fetch(url);
  assert.equal(refreshed.headers.get('x-contentera-content'), 'refreshed');
  assert.match(await refreshed.text(), /Updated CMS story/);
  assert.match(dynamic.files['/'], /Original CMS story/);
  // Outside code goes live only with the exact services that the administrator saw.
  site.connections = { meta: '123456789012345' };
  const code = await request('review');
  const given = { active: code.active, digest: code.digest };
  for (const outside of [undefined, [], ['meta:999999999999999']])
    assert.equal((await send('deploy', { ...given, options: { outside } })).status, 409);
  await request('deploy', { ...given, options: { outside: ['meta:123456789012345'] } });
  const tracked = await fetch(url);
  assert.match(tracked.headers.get('content-security-policy'), /script-src 'self' https:\/\/connect\.facebook\.net;/);
  const [, script] = (await tracked.text()).match(/<script defer src="(\/site-[a-f0-9]{16}\.js)"/);
  assert.match(await (await fetch(url + script)).text(), /fbevents\.js/);
  const bare = await request('review', { options: { outside: false } });
  const cut = await request('deploy', { active: bare.active, digest: bare.digest });
  assert.equal(cut.live.document.connections, undefined);
  const quiet = await fetch(url);
  assert.match(quiet.headers.get('content-security-policy'), /script-src 'self'; /);
  assert.doesNotMatch(await quiet.text(), /<script defer|data-cookies/);
  delete site.connections;
  await customCode();
  await elementCode();
  // Only the version that is live takes answers, and other servers need to be told how forms work.
  site.pages[3].blocks[0] = {
    ...site.pages[3].blocks[0],
    kind: 'Contact',
    nodeId: 'write-us',
    settings: {
      source: 'contact_answers',
      tracked: true,
      questions: [
        { id: 'a', label: 'Name', kind: 'short', required: true, field: 'name' },
        { id: 'b', label: 'Email', kind: 'email', field: 'email' }
      ]
    }
  };
  const write = (values, extra = {}) =>
    fetch(url + '/_forms/example/write-us', {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ values, after: 5000, ...extra })
    });
  assert.equal((await write({ a: 'Mai' })).status, 404);
  const asking = await request('review');
  const taking = await request('deploy', { active: asking.active, digest: asking.digest });
  assert.match(await (await fetch(url + '/newsletter')).text(), / data-post="\/_forms\/example\/write-us"/);
  const refused = await write({ a: '', b: 'mai@' });
  assert.deepEqual([refused.status, (await refused.json()).wrong], [422, { a: 'empty', b: 'email' }]);
  const sent = await write({ a: ' Mai ', b: 'mai@example.com', extra: 'ignored' });
  assert.deepEqual([sent.status, sent.headers.get('access-control-allow-origin')], [200, '*']);
  assert.equal((await write({ a: 'Bot' }, { trap: 'filled in' })).status, 200);
  assert.deepEqual(answered, [
    { name: 'Mai', email: 'mai@example.com', inbox: 'new' },
    { name: 'Bot', inbox: 'spam' }
  ]);
  const early = await send('export', { release: taking.history[0].id });
  assert.equal(early.status, 422);
  assert.match((await early.json()).error, /cannot reach Contentera/);
  for (const [forms, expected] of [
    [{ address: 'https://forms.example.com' }, / data-post="https:\/\/forms\.example\.com\/_forms\/example\/write-us"/],
    [{ email: 'hi@example.com' }, /href="mailto:hi@example\.com\?subject=/]
  ]) {
    site.forms = forms;
    site.connections = { meta: '123456789012345' };
    const built = await request('review');
    assert.match(built.files['/newsletter'], / data-post="\/_forms\//);
    const pack = await send('export', { active: built.active, digest: built.digest, options: { outside: ['meta:123456789012345'] } });
    const page = unzipSync(new Uint8Array(await pack.arrayBuffer()))['newsletter/index.html'];
    assert.match(Buffer.from(page).toString(), expected);
    // Pages for other servers ask for the same permission.
    assert.match(Buffer.from(page).toString(), /<script defer src="\/site-[a-f0-9]{16}\.js" data-services=/);
  }
  assert.equal((await send('form-address', { options: { address: 'http://localhost' } })).status, 422);
  // Deleting a website takes it offline here. An earlier website must not come back, not even after a restart.
  delete site.connections;
  const files = async () => (await readdir(dir)).filter((f) => /^[\w]{8}-.*\.json$/.test(f)).length;
  const own = await files();
  const next = await request('review', { id: 'another' });
  await request('deploy', { id: 'another', active: next.active, digest: next.digest });
  assert.equal((await send('site-remove', { id: 'another' }, 'viewer')).status, 403);
  await request('site-remove', { id: 'another' });
  assert.equal((await fetch(url)).headers.get('x-contentera-release'), 'sample');
  assert.equal(await files(), own);
  const restarted = new LocalTarget(dir);
  await restarted.init();
  assert.equal(restarted.current, null);
  const left = await request('history');
  assert.deepEqual([left.live, left.active], [null, 'sample']);
  assert.ok(left.history.length);
  // An earlier version of the other website still goes live again.
  await request('rollback', { release: left.history[0].id, active: 'sample' });
  await request('site-remove', { id: 'another' });
  assert.equal((await request('history')).live.number, left.history[0].number);
  await request('site-remove');
  assert.equal(await files(), 0);
  assert.equal((await write({ a: 'Mai' })).status, 404);
});

import { unzipSync } from 'fflate';
import { readFile } from 'node:fs/promises';
import { configured, bundle, publicFiles, push, verify } from './hosting.mjs';
test('portable archives preserve routes, include only required assets and validate domains', () => {
  const asset = 'studio-' + 'a'.repeat(64) + '.mjs';
  const release = {
    asset,
    files: { '/': 'Home', '/guide/trails': 'Trail' },
    digest: 'fixture',
    runtime: 'runtime'
  };
  const archive = unzipSync(bundle(release));
  assert.equal(Buffer.from(archive['guide/trails/index.html']).toString(), 'Trail');
  assert.ok(archive['robots.txt']);
  assert.equal(archive[asset], undefined);
  release.files['/'] = '/' + asset;
  for (const provider of ['docker', 'workers', 'pages']) {
    const files = unzipSync(bundle(release, { provider, domain: 'example.org', project: 'demo' }));
    assert.ok(files['public/' + asset]);
    // Each host answers /guide/trails without redirecting to another address.
    assert.ok(files[provider === 'pages' ? 'public/guide/trails.html' : 'public/guide/trails/index.html']);
    if (provider !== 'docker') assert.match(Buffer.from(files['public/_headers']).toString(), /\/site-\*\.css\n/);
    if (provider !== 'docker')
      assert.match(
        Buffer.from(files['public/_headers']).toString(),
        /\/img-\*\.webp\n {2}Cache-Control: .*immutable/
      );
    if (provider === 'workers')
      assert.ok(JSON.parse(Buffer.from(files['wrangler.json'])).routes[0].custom_domain);
    if (provider === 'docker') assert.match(Buffer.from(files.Caddyfile).toString(), /example.org/);
  }
  assert.throws(() => bundle(release, { provider: 'docker', domain: 'bad\nexample.org' }));
  assert.throws(() => bundle({ ...release, files: { '/../escape': 'x' } }));
});
test('operator targets stage files, isolate credentials and verify a release over HTTPS', async (t) => {
  const root = await mkdtemp(join(tmpdir(), 'cre-hosting-'));
  t.after(() => rm(root, { recursive: true, force: true }));
  const release = {
    asset: 'studio-' + 'b'.repeat(64) + '.mjs',
    files: { '/': 'Verified' },
    runtime: '',
    digest: 'abc'
  };
  const config = {
    name: 'example',
    site: 'site',
    project: 'demo',
    account: 'a'.repeat(32),
    domain: 'example.org'
  };
  for (const provider of ['workers', 'pages', 'custom', 'vps']) {
    const [target] = configured([{ ...config, provider, endpoint: 'https://example.org/upload' }]);
    let called = false;
    await push(target, release, {
      root,
      secret: async () => 'fixture',
      command: async (cmd, args, options) => {
        assert.equal(cmd, 'wrangler');
        assert.equal(options.env.CLOUDFLARE_API_TOKEN, 'fixture');
        assert.equal(args[0], provider === 'workers' ? 'deploy' : 'pages');
        assert.equal(await readFile(join(options.cwd, 'public/index.html'), 'utf8'), 'Verified');
        called = true;
      },
      request: async (url, opts) => {
        assert.equal(opts.redirect, 'error');
        assert.equal(url, target.endpoint);
        assert.ok(unzipSync(opts.body)['index.html']);
        called = true;
        return { ok: true };
      }
    });
    if (provider === 'vps')
      assert.equal(await readFile(join(root, 'example/current/index.html'), 'utf8'), 'Verified');
    else assert.ok(called);
    await verify(target, 'abc', async () => new Response('abc'));
    await assert.rejects(verify(target, 'abc', async () => new Response('stale')));
  }
});

import { ByteCache, loadFeeds, refresher } from './content.mjs';
import sharp from 'sharp';
test('CMS lists project guest fields and render searchable static results', async () => {
  const site = starter();
  site.pages[4].blocks[0].kind = 'Collection list';
  site.pages[4].blocks[0].settings = {
    source: 'tours',
    titleField: 'label',
    bodyField: 'details',
    filterField: 'town',
    match: 'Kyoto'
  };
  const tree = plan(site);
  const tables = await loadFeeds(tree, async (path, token) => {
    assert.equal(token, undefined);
    assert.match(path, /^\/items\/tours\?/);
    assert.equal(new URL(path, 'http://fixture').searchParams.get('fields'), 'label,details,town');
    return [{ label: 'Kyoto gardens', details: 'First tour', town: 'Kyoto', private: 'excluded' }];
  });
  const { files: pages } = compile(tree, { images: {}, stories: [], tables }, 'runtime.mjs');
  assert.match(pages['/thanks'], /Kyoto gardens/);
  assert.doesNotMatch(pages['/thanks'], /excluded/);
  assert.doesNotMatch(pages['/'], /Kyoto gardens/);
});
test('coalesces refreshes and falls back on errors, with bounded page cache', async () => {
  const cache = new ByteCache(6);
  cache.set('a', '1234');
  cache.set('b', '5678');
  assert.equal(cache.get('a'), undefined);
  let n = 0;
  const read = refresher(async () => {
    n++;
    throw Error('offline');
  });
  const release = {};
  assert.deepEqual(await Promise.all([read(release, '/'), read(release, '/')]), [null, null]);
  assert.equal(n, 1);
});
test('large photos become WebP files for phones, tablets and desktops', async () => {
  const photo = (width, height) =>
    sharp({ create: { width, height, channels: 3, background: 'red' } }).png().toBuffer();
  const source = 'data:image/png;base64,' + (await photo(3000, 1500)).toString('base64');
  const result = await responsive(source);
  assert.match(
    result.srcset,
    /^(\/img-[a-f0-9]{16}\.webp (480|960|1440|1920)w(, )?){4}$/
  );
  assert.ok(result.srcset.endsWith(result.src + ' 1920w'));
  const meta = await sharp(Buffer.from(result.files[result.src.slice(1)], 'base64')).metadata();
  assert.deepEqual([meta.format, meta.width, meta.height], ['webp', 1920, 960]);
  assert.deepEqual(await responsive(source), result);
  const small = await responsive('data:image/png;base64,' + (await photo(300, 200)).toString('base64'));
  assert.equal(small.srcset, undefined);
  assert.equal(Object.keys(small.files).length, 1);
  const card = await social(source);
  const shared = await sharp(Buffer.from(card.files[card.src.slice(1)], 'base64')).metadata();
  assert.deepEqual([shared.format, shared.width, shared.height], ['jpeg', 1200, 630]);
  assert.match((await icon(source)).src, /^\/icon-[a-f0-9]{16}\.png$/);
  const page = '<img src="' + result.src + '" srcset="' + result.srcset + '">';
  assert.equal(Object.keys(pick([page], { ...result.files, ...card.files })).length, 4);
  assert.deepEqual(Object.keys(previewAssets([page], result.files)), [result.src.slice(1)]);
});
test('pages describe themselves to search engines and social apps', () => {
  const site = starter();
  const build = () => {
    const tree = plan(site);
    const shared = { [site.pages[0].id]: '/img-0123456789abcdef.jpg' };
    const data = { images: {}, stories: [], icon: '/icon-0123456789abcdef.svg', shared };
    return { tree, files: compile(tree, data, 'runtime.mjs').files };
  };
  const plainBuild = build();
  assert.doesNotMatch(plainBuild.files['/'], /canonical|og:url|og:image/);
  assert.equal(listing(plainBuild.tree)['sitemap.xml'], undefined);
  site.seo = { name: 'A "quoted" <name>', url: 'https://example.com', lang: 'vi' };
  site.pages[1].seo = { hidden: true };
  const { tree, files } = build();
  assert.match(files['/'], /<html lang="vi">/);
  assert.match(files['/'], /<link rel="canonical" href="https:\/\/example\.com\/">/);
  assert.match(files['/'], /og:image" content="https:\/\/example\.com\/img-0123456789abcdef\.jpg"/);
  assert.match(files['/'], /content="A &quot;quoted&quot; &lt;name&gt;"/);
  assert.match(files['/guides'], /name="robots" content="noindex"/);
  assert.doesNotMatch(files['/guides'], /canonical/);
  const { 'sitemap.xml': map, 'robots.txt': robots } = listing(tree);
  assert.match(map, /<loc>https:\/\/example\.com\/<\/loc>/);
  assert.doesNotMatch(map, /guides/);
  assert.match(robots, /Sitemap: https:\/\/example\.com\/sitemap\.xml/);
  assert.match(initialIcon(tree), />A<\/text>/);
});
