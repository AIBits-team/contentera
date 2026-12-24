import { render } from 'svelte/server';
import Page from '../src/lib/website/Page.svelte';
import { parseSite, section, starter, unreachable } from '../src/lib/website/site';
import { contrast, feeds, forms, groups, staticDocument, webfonts } from '../src/lib/website/catalog';
import { usedFonts } from '../src/lib/website/fontset';
import { modern } from '../src/lib/website/look';
import { upgrade } from '../src/lib/website/upgrade';
import CookieBanner from '../src/lib/website/CookieBanner.svelte';
import { asks, codes, outside, signature, snippets, withoutOutside } from '../src/lib/website/connections';
import { marked } from '../src/lib/website/snippets';
import { preview } from '../src/lib/website/seo';
import { row } from '../src/lib/website/grid';
import { expand, feedsOf, pathsOf } from '../src/lib/website/entries';
import { art } from '../src/lib/website/art';
import { diagnose } from '../src/lib/website/checks';
import { binding, useSnapshot } from './snapshot.mjs';
import classes from '../src/lib/styles/website.css?inline';
import widget from '../src/lib/website/Widget.svelte?raw';
import list from '../src/lib/website/DataWidget.svelte?raw';
import picture from '../src/lib/website/Art.svelte?raw';
import { classesIn, link, stylist } from './sheet.mjs';
import { valuesOf } from '../src/lib/website/own';
export { own } from '../src/lib/website/own';
/** The owner's values in finished HTML, for an engine that did not write it. */
export const valuesIn = (html) => valuesOf(classesIn(html));
export { starter, parseSite, upgrade, webfonts, groups, art, codes, outside, signature, withoutOutside };
export { pageTemplates, templatePage } from '../src/lib/website/templates';
export { contentPages, expand, fieldsFor, feedsOf, most, shotsOf, sorting, survey, toEntry } from '../src/lib/website/entries';
export { formsIn, answerRow } from '../src/lib/website/form';
export { fault } from '../src/lib/website/questions';
export { zipSync } from 'fflate';
/** Gives a finished page its CSS file. */
export const dress = stylist(classes, widget + list + picture);
const registry = new Map(
  Object.entries(groups).flatMap(([group, kinds]) =>
    kinds.map((kind) => [
      kind,
      {
        group,
        interactive: feeds.includes(kind) || ['Modal', 'Tabs', 'Carousel', 'Countdown'].includes(kind),
        // These need only the small site script.
        light: [
          'YouTube',
          'Vimeo',
          'Map',
          'Flash banner',
          'Popup',
          'Floating button',
          'Section menu',
          'Before and after',
          ...forms
        ].includes(kind)
      }
    ])
  )
);
/** Carousels of the new design need only the small site script. */
const slides = (block, theme) => block.kind === 'Carousel' && modern(theme);
/** Widgets that need Svelte in the browser. */
const runs = (block, theme) => !!registry.get(block.kind)?.interactive && !slides(block, theme);
/** A page for addresses that do not exist, with the website's own navigation and theme. */
function missing({ pages, theme }) {
  const [home] = pages;
  const bar = (kind) => home.blocks.filter((b) => b.kind === kind).slice(0, 1);
  const blocks = [
    ...bar('Header'),
    {
      ...section('Text', 'Page not found'),
      text: 'This page may have moved, or the address may have a typing mistake.',
      buttons: [{ label: 'Go to ' + home.name, kind: 'page', to: home.id }]
    },
    ...bar('Footer')
  ];
  const page = {
    ...home,
    id: 'not-found',
    name: 'Page not found',
    path: '/404',
    seo: { hidden: true },
    // Earlier designs show page links instead of buttons.
    links: theme?.look || blocks.length > 1 ? home.links : [{ label: 'Go to ' + home.name, to: home.id }],
    blocks,
    grids: blocks.map(() => row([12], 1))
  };
  return {
    props: { page, index: 0, theme },
    interactive: false,
    nodes: [],
    media: new Set(blocks.map((b) => b.image).filter(Boolean)),
    stories: false,
    bindings: []
  };
}
/** The banner for the start of each page, and the button that opens it again for the end. */
function cookies(site, paths) {
  const href = (id) => paths[id];
  return [false, true].map((again) => render(CookieBanner, { props: { site, href, again } }).body);
}
/**
 * `stock` has the entries of each content page. Without it a content page stays one page, as it was designed.
 */
export function plan(input, stock) {
  const site = parseSite(input);
  // Answers find their form by this name, and all pages of one design share the form.
  for (const page of site.pages)
    page.blocks.forEach((b, i) => {
      if (forms.includes(b.kind)) b.nodeId ??= page.id + '-' + i;
    });
  const paths = pathsOf(site, stock);
  const places = new Map(site.pages.map((p, i) => [p.id, i]));
  const made = stock ? expand(site, stock) : site.pages;
  const images = new Set();
  let articles = false;
  const pages = made.map((page) => {
    const index = places.get(page.of ?? page.id);
    const bindings = [];
    const media = new Set();
    let stories = false;
    let interactive = false;
    const asks = page.blocks.some((b) => forms.includes(b.kind));
    let light = !!site.visits;
    const nodes = page.blocks.map((block, i) => {
      const spec = registry.get(block.kind);
      if (!spec) throw Error('Unknown widget ' + block.kind + '.');
      if (feeds.includes(block.kind)) bindings.push(binding(block.settings));
      const o = block.settings ?? {};
      interactive ||= runs(block, site.theme);
      light ||=
        [block.motions, block.show, o.slides, o.marquee, o.zoom].some(Boolean) ||
        spec.light ||
        slides(block, site.theme) ||
        (block.kind === 'Video' && !!o.autoplay);
      stories ||= block.kind === 'Articles';
      const listed = block.listing?.items ?? [];
      for (const id of [block.image, ...[...(block.settings?.entries ?? []), ...listed].map((e) => e.image)])
        if (id) {
          images.add(id);
          media.add(id);
        }
      return { key: block.nodeId ?? page.id + ':' + i, kind: block.kind, group: spec.group };
    });
    for (const { band } of page.grids)
      if (band?.image) {
        images.add(band.image);
        media.add(band.image);
      }
    articles ||= stories;
    return { props: { page, index, theme: site.theme }, interactive, light, nodes, media, stories, bindings, asks };
  });
  const shared = new Map();
  for (const { props } of pages) {
    const { image } = preview(site, props.page);
    if (image) shared.set(props.page.id, image);
  }
  return {
    engine: site.engine,
    pages,
    feeds: stock ? feedsOf(site, stock) : [],
    paths,
    seo: site.seo ?? {},
    visits: !!site.visits,
    // Everything that the cookie banner and the connected services need.
    connected: site.connections || site.code
      ? {
          services: Object.fromEntries(outside(site).map((s) => [s.id, s.code])),
          search: site.connections?.search,
          code: snippets(site),
          banner: asks(site).length && !site.banner?.own ? cookies(site, paths) : null
        }
      : null,
    reach: site.forms,
    shared,
    missing: missing(site),
    images: [...images],
    articles,
    warnings: [
      ...unreachable(site).map((p) => 'Unreachable: ' + p.name),
      ...diagnose(site).map((f) => f.detail)
    ]
  };
}
/** The families a page really uses, in the theme or in a formatted text field. */
export function fontsOf({ page, theme }) {
  return usedFonts(
    theme,
    page.blocks.flatMap((b) => Object.values(b.typography ?? {}).map((face) => face?.font))
  );
}
const typefaces = (props, faces) =>
  fontsOf(props)
    .map((name) => faces[name] ?? '')
    .join('');
/** What the CSS file of a page starts with, before the classes. */
export function foundation(props, faces) {
  return (
    'body{margin:0;font:16px system-ui}*{box-sizing:border-box}' +
    (modern(props.theme)
      ? 'html{background:' +
        props.theme.paper +
        ';scroll-behavior:smooth}@media(prefers-reduced-motion:reduce){html{scroll-behavior:auto}}'
      : '') +
    (props.page.blocks.some((b) => b.motions) ? 'html[data-starting] [data-enter]{opacity:0}' : '') +
    typefaces(props, faces)
  );
}
/** Style elements in the closed boxes of a website. A box follows the rules of the page around it. */
export function boxStyles(site) {
  return site.pages
    .flatMap((p) => p.blocks)
    .filter((b) => b.kind === 'HTML and CSS')
    .flatMap((b) => [...staticDocument(b.text).matchAll(/<style>([^]*?)<\/style>/gi)].map((m) => m[1].replace(/\r\n?/g, '\n')));
}
const escape = (s) =>
  String(s)
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;');
const meta = (key, value, attribute = 'property') =>
  value ? '<meta ' + attribute + '="' + key + '" content="' + escape(value) + '">' : '';
/** The title, description, social preview and icon of one page. */
function about({ seo, feeds }, { page, theme }, data) {
  const { title, description, url } = preview({ seo }, page);
  const hidden = page.seo?.hidden;
  const picture = data.shared?.[page.id];
  return (
    '<title>' +
    escape(title) +
    '</title>' +
    meta('description', description, 'name') +
    (hidden ? meta('robots', 'noindex', 'name') : '') +
    (url && !hidden ? '<link rel="canonical" href="' + escape(url) + '">' : '') +
    (data.icon ? '<link rel="icon" href="' + data.icon + '">' : '') +
    (data.icon?.endsWith('.png') ? '<link rel="apple-touch-icon" href="' + data.icon + '">' : '') +
    (feeds ?? [])
      .map((f) => '<link rel="alternate" type="application/rss+xml" title="' + escape(f.title) + '" href="' + f.path + '">')
      .join('') +
    meta('theme-color', theme?.accent, 'name') +
    meta('og:type', 'website') +
    meta('og:title', title) +
    meta('og:description', description) +
    meta('og:site_name', seo.name) +
    meta('og:url', hidden ? '' : url) +
    // Social apps ignore a picture without a full address.
    (picture && seo.url
      ? meta('og:image', seo.url + picture) +
        meta('og:image:width', '1200') +
        meta('og:image:height', '630') +
        meta('twitter:card', 'summary_large_image', 'name')
      : meta('twitter:card', 'summary', 'name'))
  );
}
/** Files that describe the whole website to search engines. */
export function listing(tree) {
  const { url } = tree.seo;
  const paths = tree.pages
    .map((p) => p.props.page)
    .filter((p) => !p.seo?.hidden && p.path !== '/404')
    .map((p) => p.path);
  return {
    ...Object.fromEntries((tree.feeds ?? []).map((f) => [f.path.slice(1), f.xml])),
    'robots.txt': 'User-agent: *\nAllow: /\n' + (url ? 'Sitemap: ' + url + '/sitemap.xml\n' : ''),
    ...(url
      ? {
          'sitemap.xml':
            '<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n' +
            paths.map((p) => '<url><loc>' + escape(url + p) + '</loc></url>\n').join('') +
            '</urlset>\n'
        }
      : {})
  };
}
/** The default tab icon: the first letter of the website in its accent color. */
export function initialIcon({ seo, pages }) {
  const { page, theme } = pages[0].props;
  const bar = page.blocks.find((b) => b.kind === 'Header' || b.kind === 'Logo');
  const letter = [...(seo.name ?? bar?.heading ?? page.name).trim()][0]?.toUpperCase() ?? 'W';
  const fill = theme?.accent ?? '#194b40';
  return (
    '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><rect width="64" height="64" rx="14" fill="' +
    fill +
    '"/><text x="32" y="45" font-family="system-ui,sans-serif" font-size="38" font-weight="700" text-anchor="middle" fill="' +
    (contrast(fill, '#ffffff') >= 4.5 ? '#ffffff' : '#111111') +
    '">' +
    escape(letter) +
    '</text></svg>'
  );
}
/**
 * Runs right after each flash banner and inside each element with a condition, so nothing shows and
 * then disappears. The first animated element runs it too. It leaves no trace in the page.
 */
function timed(body, script) {
  let first = true;
  return body
    .replaceAll('</aside>', '</aside>' + script)
    .replace(/<section(?=[^>]*\sdata-(?:show|enter)=)[^>]*>/g, (tag) => {
      const needed = first || tag.includes(' data-show=');
      first = false;
      return needed ? tag + script : tag;
    });
}
/** Custom code of one page, by its place. Code that needs permission waits in templates, where nothing runs. */
function codeFor(page, { connected, test }) {
  const parts = { head: '', start: '', end: '' };
  for (const s of connected?.code ?? []) {
    if (s.pages && !s.pages.includes(page.of ?? page.id)) continue;
    const code = test ? marked(s) : s.code;
    // Without Contentera's banner the owner's own one asks, so nothing waits here.
    const now = s.needs === 'necessary' || !connected.banner;
    parts[s.place] += now ? code + '\n' : '<template data-wait="' + s.needs + '">' + code + '</template>';
  }
  return parts;
}
/** Adds the line of the page where each marked script starts, because a browser counts its errors from there. */
export function numbered(html) {
  let at = 0;
  let line = 1;
  return html.replace(/ data-code="[\w-]+:\d+(?=")/g, (mark, offset) => {
    for (; at < offset; at++) if (html[at] === '\n') line++;
    return mark + ':' + line;
  });
}
/** Everything around the content of one page. Both engines write the same page from it. */
function parts(tree, { props, light }, data, faces, small, consent, island) {
  const { paths, connected } = tree;
  const services = Object.keys(connected?.services ?? {}).length;
  const [banner, again] = connected?.banner ?? ['', ''];
  const { head, body: markup } = render(Page, { props: { ...props, href: (id) => paths[id], island } });
  const script = '<script src="/' + small + '"></script>';
  const body = light ? timed(markup, script) : markup;
  const code = codeFor(props.page, tree);
  const waits = Object.values(code).some((part) => part.includes('<template data-wait='));
  // The redesigned page marks its own header, main and footer areas.
  const tag = modern(props.theme) ? 'div' : 'main';
  return {
    lang: tree.seo.lang ?? 'en',
    visits: tree.visits,
    test: tree.test?.key,
    head:
      '<meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">' +
      (tree.test ? '<script src="/' + tree.test.script + '"></script>' : '') +
      about(tree, props, data) +
      // Google looks for this on the home page only.
      (props.page.path === '/' ? meta('google-site-verification', connected?.search, 'name') : '') +
      (services || waits || banner
        ? '<script defer src="/' +
          consent +
          '" data-services="' +
          escape(JSON.stringify(connected.services)) +
          '"></script>'
        : '') +
      link +
      head +
      code.head,
    start: banner + code.start + '<' + tag + ' id="site">',
    body,
    end: '</' + tag + '>' + again,
    // One copy is enough when a banner already loads it.
    last: (light && body === markup ? script : '') + code.end
  };
}
/** The pictures and collection items that widgets need in the browser. */
function snapshot({ media, stories, bindings }, data) {
  return {
    images: Object.fromEntries([...media].map((id) => [id, data.images[id]])),
    tables: Object.fromEntries(
      bindings.map((b) => {
        const k = JSON.stringify(b);
        return [k, data.tables[k]];
      })
    ),
    stories: stories ? data.stories : [],
    ...(data.forms ? { forms: data.forms, lang: data.lang } : {})
  };
}
/** The most HTML of one website. */
export const limit = 64000000;
/** The pages by path, and the CSS files that they use by name. */
export function compile(tree, data, runtime, faces = {}, small = 'site.js', consent = 'consent.js') {
  const { paths } = tree;
  const files = Object.create(null);
  const sheets = {};
  let bytes = 0;
  useSnapshot(data);
  try {
    for (const page of tree.pages) {
      const { props, interactive } = page;
      const p = parts(tree, page, data, faces, small, consent);
      const state = interactive
        ? JSON.stringify({ props, paths, data: snapshot(page, data) }).replaceAll('<', '\\u003c')
        : '';
      let html =
        '<!doctype html><html lang="' +
        p.lang +
        '"' +
        (p.visits ? ' data-visits' : '') +
        (p.test ? ' data-test="' + p.test + '"' : '') +
        '><head>' +
        p.head +
        '</head><body>' +
        p.start +
        p.body +
        p.end +
        (interactive
          ? '<script type="application/json" id="contentera-data">' +
            state +
            '</script><script type="module" src="/' +
            runtime +
            '"></script>'
          : '') +
        p.last +
        '</body></html>';
      const dressed = dress(html, foundation(props, faces), interactive);
      html = tree.test ? numbered(dressed.html) : dressed.html;
      sheets[dressed.name] = dressed.css;
      bytes += Buffer.byteLength(html);
      if (bytes > limit) throw Error('Release exceeds 64 MB.');
      files[props.page.path] = html;
    }
    return { files, sheets };
  } finally {
    useSnapshot(null);
  }
}
/**
 * One page for the Astro engine: finished HTML with the widgets that run in the browser between its pieces.
 * The snapshot stays set, because Astro renders those widgets after this returns.
 */
export function pieces(tree, page, data, faces, small, consent) {
  useSnapshot(data);
  const { blocks } = page.props.page;
  const { theme } = page.props;
  const { body, ...around } = parts(tree, page, data, faces, small, consent, (b) => runs(b, theme));
  const content = body
    .split(/<contentera-island data-n="(\d+)"><\/contentera-island>/)
    .map((piece, i) => {
      if (i % 2 === 0) return { html: piece };
      const block = blocks[Number(piece)];
      const media = (block.settings?.entries ?? []).map((e) => e.image).filter(Boolean);
      const bindings = feeds.includes(block.kind) ? [binding(block.settings)] : [];
      return { widget: { block, fresh: modern(theme), data: snapshot({ media, bindings }, data) } };
    });
  return { ...around, content };
}
