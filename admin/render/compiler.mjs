import { render } from 'svelte/server';
import Page from '../src/lib/website/Page.svelte';
import { parseSite, section, starter, unreachable } from '../src/lib/website/site';
import { contrast, feeds, forms, groups, staticDocument, webfonts } from '../src/lib/website/catalog';
import { usedFonts } from '../src/lib/website/fontset';
import { basics, modern, shown, versions } from '../src/lib/website/look';
import { withDarkPicture, withSwitch } from '../src/lib/website/lookswitch';
import { upgrade } from '../src/lib/website/upgrade';
import CookieBanner from '../src/lib/website/CookieBanner.svelte';
import AppPart from '../src/lib/website/AppPart.svelte';
import { appName, savable, siteName } from '../src/lib/website/app';
import CodeBox from '../src/lib/website/CodeBox.svelte';
import { asks, codes, outside, signature, snippets, uses, withoutOutside } from '../src/lib/website/connections';
import { elementName, isBox, runsCode, styleClass } from '../src/lib/website/element';
import { boxCss, elementCss } from '../src/lib/website/styling';
import { jsFault } from '../src/lib/website/syntax';
import { boxFile } from './box.mjs';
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
import { withoutHidden } from '../src/lib/website/themes';
export { within } from './sheet.mjs';
export { blankFiles, brandValues, canHave, editManifest, guide, hardToRead, idFrom, isText, lookFiles, nextVersion, showcase } from '../src/lib/website/themeauthor';
export { allowed, allowScripts, drawnBy, fontTheme, ownKind, ownSection, parseManifest, themeRef, useTheme } from '../src/lib/website/themes';
import { rule, valuesOf } from '../src/lib/website/own';
export { own } from '../src/lib/website/own';
/** The owner's values in finished HTML, for an engine that did not write it. */
export const valuesIn = (html) => valuesOf(classesIn(html));
export { starter, parseSite, upgrade, webfonts, groups, art, codes, outside, signature, uses, withoutOutside };
export { pageTemplates, templatePage } from '../src/lib/website/templates';
export { baseOf, contentPages, expand, fieldsFor, feedsOf, most, shotsOf, sorting, survey, toEntry } from '../src/lib/website/entries';
export { formsIn, answerRow } from '../src/lib/website/form';
export { fault } from '../src/lib/website/questions';
export { unzipSync, zipSync } from 'fflate';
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
/** What an installable website needs. `script` and the pictures are set by the service that builds the files. */
function installable(site, made) {
  const { app, seo } = site;
  const theme = shown(site.theme);
  const chosen = savable(site.pages).filter((p) => app.pages.includes(p.id)).map((p) => p.path);
  const color = app.color ?? theme.accent;
  return {
    name: appName(site),
    title: siteName(site),
    color,
    ink: contrast(color, '#ffffff') >= 4.5 ? '#ffffff' : '#111111',
    paper: theme.paper,
    icon: app.letter ? undefined : seo?.icon,
    paths: made.map((p) => p.path).filter((path) => chosen.includes(path)),
    /** Writes what visitors see of it, once the icon has a name. */
    dress(icon) {
      const part = (offline) => render(AppPart, { props: { site, icon, offline } }).body;
      return { offer: app.quiet ? '' : part(false), offline: part(true) };
    }
  };
}
const lookScript = ({ look }, theme) => (modern(theme) && theme.mode === 'switch' ? '<script src="/' + look + '"></script>' : '');
/** The page for addresses that are not saved, when there is no connection. */
export function offlinePage(tree, data, faces) {
  const { theme, page } = tree.pages[0].props;
  const { offline, script, color } = tree.app;
  const html =
    '<!doctype html><html lang="' + (tree.seo.lang ?? 'en') + '"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">' +
    meta('robots', 'noindex', 'name') + meta('theme-color', color, 'name') + '<title>' + escape(tree.app.title) + '</title>' +
    '<link rel="icon" href="' + data.icon + '"><script defer src="/' + script + '"></script>' + link + lookScript(tree, theme) + '</head><body>' + offline + '</body></html>';
  return dress(html, foundation({ theme, page: { ...page, blocks: [] } }, faces));
}
/**
 * `stock` has the entries of each content page. Without it a content page stays one page, as it was designed.
 * `theme` is the manifest of the website's theme.
 */
export function plan(input, stock, theme) {
  const site = parseSite(input);
  // Answers and scripts find their element by this name, and all pages of one design share it.
  for (const page of site.pages)
    page.blocks.forEach((b, i) => {
      if (forms.includes(b.kind) || b.code || b.events) b.nodeId ??= page.id + '-' + i;
    });
  site.pages = site.pages.map((page) => withoutHidden(site, page, theme));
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
      for (const id of [block.image, block.settings?.darkImage, ...[...(block.settings?.entries ?? []), ...listed].map((e) => e.image)])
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
    package: site.package,
    site: { banner: site.banner, seo: site.seo, pages: [] },
    pages,
    feeds: stock ? feedsOf(site, stock) : [],
    paths,
    seo: site.seo ?? {},
    visits: !!site.visits,
    // Everything that the cookie banner and the connected services need.
    connected: site.connections || codes(site).length
      ? {
          services: Object.fromEntries(outside(site).map((s) => [s.id, s.code])),
          search: site.connections?.search,
          code: snippets(site),
          elements: codes(site).flatMap((s) => (s.element ? [s.element] : [])),
          banner: asks(site).length && !site.banner?.own ? cookies(site, paths) : null
        }
      : null,
    reach: site.forms,
    app: site.app ? installable(site, made) : null,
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
/** Which version the browser shows. `light dark` follows the visitor's device. */
const schemeOf = ({ mode }) => (mode === 'dark' ? 'dark' : 'light dark');
/** What the CSS file of a page starts with, before the classes. */
export function foundation(props, faces) {
  return (
    'body{margin:0;font:16px system-ui}*{box-sizing:border-box}' +
    (modern(props.theme)
      ? rule('html', 'background:' + basics(props.theme)['--paper'] + (props.theme.mode ? ';color-scheme:' + schemeOf(props.theme) : '') + ';scroll-behavior:smooth') +
        (props.theme.mode === 'switch' ? chosen : '') +
        '@media(prefers-reduced-motion:reduce){html{scroll-behavior:auto}}'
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
/** The color of the browser's own bars. */
function themeColor(chosen, theme) {
  if (chosen || !theme) return meta('theme-color', chosen, 'name');
  const [light, dark] = versions(theme).map((v) => v.theme.accent);
  const one = meta('theme-color', light, 'name');
  return dark ? one.replace('>', ' media="(prefers-color-scheme: light)">') + meta('theme-color', dark, 'name').replace('>', ' media="(prefers-color-scheme: dark)">') : one;
}
/** The title, description, social preview and icon of one page. */
function about({ seo, feeds, app }, { page, theme }, data) {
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
    (app
      ? '<link rel="manifest" href="/manifest.webmanifest"><link rel="apple-touch-icon" href="' + data.touch + '">' +
        meta('apple-mobile-web-app-title', app.name, 'name') + '<script defer src="/' + app.script + '"></script>'
      : data.icon?.endsWith('.png') ? '<link rel="apple-touch-icon" href="' + data.icon + '">' : '') +
    (feeds ?? [])
      .map((f) => '<link rel="alternate" type="application/rss+xml" title="' + escape(f.title) + '" href="' + f.path + '">')
      .join('') +
    themeColor(app?.color, theme) +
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
  const fill = shown(theme).accent;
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
/** The JavaScript of the elements on one page. Each piece stands in its own script, so a mistake stops only that one. */
function elementCode(page, { connected, test }) {
  return (connected?.elements ?? [])
    .filter((e) => e.page === (page.of ?? page.id) && !e.box)
    .map(({ node, block: { code } }) => {
      const script =
        '<script' + (test ? ' data-code="' + node + ':0"' : '') +
        '>(window.elementCode??=[]).push(["' + node + '","' + code.on + '",async function(element,event){\n' + code.js + '\n}])</script>';
      return code.needs === 'necessary' || !connected.banner ? script : '<template data-wait="' + code.needs + '">' + script + '</template>';
    })
    .join('');
}
const tidy = (css) => css.replace(/\/\*[^]*?\*\//g, '').replace(/\n\s*/g, '\n').trim();
const known = new Map();
/** The same styles give the same CSS, so a build after a small change stays fast. */
async function kept(key, make) {
  if (!known.has(key)) {
    const made = await make();
    if (known.size >= 500) known.delete(known.keys().next().value);
    known.set(key, made);
  }
  return known.get(key);
}
/** What the visitor chose wins over the device. */
const chosen = 'html[data-look=light]{color-scheme:light}html[data-look=dark]{color-scheme:dark}';
/** The look of the website for a closed box, which sees nothing of the page around it. */
const boxTheme = (theme) =>
  theme
    ? rule(
        ':root',
        Object.entries({
          ...basics(theme),
          '--muted': 'color-mix(in srgb,var(--ink-base) 72%,var(--paper))',
          '--brand': 'var(--accent)',
          ...(versions(theme)[0].dark || versions(theme)[1] ? { 'color-scheme': schemeOf(theme) } : {})
        })
          .flatMap(([name, value]) => (value === undefined ? [] : [name + ':' + value]))
          .join(';')
      ) + 'body{color:var(--ink-base)}' +
      (modern(theme) && theme.mode === 'switch' ? chosen : '')
    : '';
/**
 * The own styles and Code widgets of the pages. Both take Tailwind, which answers later, so this runs before
 * the pages are written. Returns the files of the boxes and what the owner has to know.
 */
export async function prepare(tree) {
  const files = {};
  const warnings = [];
  const faults = [];
  tree.styles = {};
  tree.boxes = {};
  const seen = new Set();
  for (const { props } of tree.pages) {
    const { page, theme } = props;
    // All pages of one design share their code and styles.
    const design = page.of ?? page.id;
    if (seen.has(design)) continue;
    seen.add(design);
    const styled = new Map(page.blocks.flatMap((b) => (styleClass(b) ? [[styleClass(b), b.code]] : [])));
    if (styled.size) {
      const list = [...styled].map(([name, { tailwind, css }]) => [name, { tailwind, css }]);
      const { css, unknown } = await kept(JSON.stringify(list), () => elementCss(list));
      tree.styles[design] = tidy(css);
      if (unknown.length) warnings.push(page.name + ': Tailwind does not know ' + [...new Set(unknown)].join(', ') + '.');
    }
    for (const b of page.blocks) {
      if (!isBox(b) && !runsCode(b)) continue;
      const name = elementName(b, page);
      const wrong = b.code.js && jsFault(b.code.js, isBox(b));
      if (wrong) faults.push('The JavaScript of ' + name + ' on ' + page.name + ' has a mistake. ' + wrong);
      if (!isBox(b)) continue;
      const look = boxTheme(theme);
      const { html, js, css } = b.code;
      const box = boxFile({ html, js, css: tidy(await kept(JSON.stringify([html, js, css, look]), () => boxCss(b.code, look))), name, lang: tree.seo.lang ?? 'en', test: !!tree.test, flips: modern(theme) && theme.mode === 'switch' });
      Object.assign(files, box.files);
      tree.boxes[b.nodeId] = box.name;
    }
  }
  return { files, warnings, faults };
}
/** A section of a theme with what the website adds: the button for the dark version, and the dark logo. */
function finished(html, { kind, image, settings }, theme, { images }) {
  const text = withSwitch(html, theme.mode === 'switch', kind === 'Header');
  const [light, dark] = [image, settings?.darkImage].map((id) => id && images[id]);
  return light && dark ? withDarkPicture(text, light.src, dark) : text;
}
/** Everything around the content of one page. Both engines write the same page from it. */
function parts(tree, { props, light, drawn, scripts = [] }, data, faces, small, consent, island) {
  const { paths, connected } = tree;
  const services = Object.keys(connected?.services ?? {}).length;
  const [banner, again] = connected?.banner ?? ['', ''];
  const { head, body: content } = render(Page, { props: { ...props, href: (id) => paths[id], island, drawn: drawn && Object.keys(drawn).map(Number) } });
  const markup = content.replace(/(<contentera-box data-n="(\d+)">)/g, (start, _, n) => {
    const b = props.page.blocks[n];
    const waits = b.code.needs === 'necessary' || !connected.banner ? undefined : b.code.needs;
    const box = { site: tree.site, name: elementName(b, props.page), src: '/' + tree.boxes?.[b.nodeId], height: b.code.height, waits };
    return start + render(CodeBox, { props: box }).body;
  });
  const script = '<script src="/' + small + '"></script>';
  const timely = light ? timed(markup, script) : markup;
  // Last, because nothing above may take the HTML of a theme for its own.
  const body = drawn ? timely.replace(/<contentera-theme data-n="(\d+)"><\/contentera-theme>/g, (_, n) => finished(drawn[n], props.page.blocks[n], props.theme, data)) : timely;
  const code = codeFor(props.page, tree);
  code.end += elementCode(props.page, tree);
  // Elements that run code, and boxes that tell their height.
  const acts = (connected?.elements ?? []).some((e) => e.page === (props.page.of ?? props.page.id));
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
      (services || waits || banner || acts
        ? '<script defer src="/' +
          consent +
          '" data-services="' +
          escape(JSON.stringify(connected.services)) +
          '"></script>'
        : '') +
      link +
      // Before anything shows, so that nobody sees the wrong version first.
      lookScript(tree, props.theme) +
      head +
      code.head,
    start: banner + code.start + '<' + tag + ' id="site">',
    body,
    end: '</' + tag + '>' + (tree.app?.offer ?? '') + again,
    // Allowed scripts of the theme come last. One copy of ours is enough when a banner already loads it.
    last: (light && timely === markup ? script : '') + code.end + scripts.join('')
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
      const dressed = dress(html, foundation(props, faces), interactive, tree.styles?.[props.page.of ?? props.page.id]);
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
