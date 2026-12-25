import { staticDocument, manual, isRecent, isLatest, groups, legacy, theme, initial, options, type Options, type Theme } from './catalog';
import { drawing, sample } from './drawing';
import { parseType, type Typography } from './typography';
import { parseResponsive, type Responsive } from './responsive';
import { parseActions, prune, type Action } from './buttons';
import { parsePageSeo, parseSiteSeo, type PageSeo, type SiteSeo } from './seo';
import { parseApp, type App } from './app';
import { parseSnippets, type Snippet } from './snippets';
import { parseBanner, parseConnections, type Banner, type Connections } from './connections';
import { parseCode, parseSignals, type ElementCode, type Signal } from './element';
import { parseReach, type FormReach } from './form';
import { checkFonts } from './fontset';
import { parseMotions, parseRules, type Motion, type Rules } from './motion';
import { parseEntries, parseFields, type Entries, type Fields, type Listing } from './entries';
import { parseOwn, parsePackage, parseThemed, type OwnPart, type SitePackage, type Themed } from './themes';
import { rows, migrate, parseGrids, type Grid } from './grid';
import type { CreateCollectionInput } from '../api/types';
export const collection = 'studio_sites';
export const schema: CreateCollectionInput = {
  name: collection,
  display_name: 'Websites',
  show_in_menu: false, // people manage it in Website Studio
  workflow: 'draft_publish',
  mode: 'typed',
  description: 'Website Studio. One site per item. Publish the complete graph together.',
  fields: [
    { name: 'name', type: 'string' },
    { name: 'document', type: 'json' }
  ]
};
export const kinds = Object.values(groups).flat();
export type Kind = (typeof kinds)[number];
export type Block = {
  nodeId?: string;
  kind: Kind;
  heading: string;
  text: string;
  color: string;
  image: string;
  action?: number;
  buttons?: Action[];
  settings?: Options;
  responsive?: Responsive;
  typography?: Typography;
  motions?: Motion[];
  /** Visitors see the element only if these are true. */
  show?: Rules;
  /** JavaScript and styles of this element. In a Code widget, the widget itself. */
  code?: ElementCode;
  /** Events for the connected services. */
  events?: Signal[];
  /** Parts that come from the entry, on a content page. */
  fields?: Fields;
  /** The section of a theme that this element is, if only one theme can draw it. */
  own?: OwnPart;
  /** Settings that only a theme has, by the ID of the theme. */
  themed?: Themed;
  /** Only while a page is shown, never saved: formatted text of an entry, a missing picture and an entry list. */
  html?: string;
  bare?: true;
  listing?: Listing;
};
export type Link = { label: string; to: string };
export type WebPage = {
  id: string;
  name: string;
  path: string;
  x: number;
  y: number;
  seo?: PageSeo;
  /** Set for a content page: this one design stands for every entry of a collection. */
  entries?: Entries;
  links: Link[];
  blocks: Block[];
  grids: Grid[];
};
export type Site = {
  version: 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 | 11 | 12 | 13 | 14 | 15 | 16 | 17 | 18 | 19 | 20 | 21 | 22 | 23 | 24 | 25 | 26;
  /** Astro builds the published pages. Without it, the Svelte engine does. */
  engine?: 'astro';
  seo?: SiteSeo;
  /** The owner allows a marker in the browser that tells first and returning visitors apart. */
  visits?: true;
  /** Tools that measure visits and ads, by their IDs. */
  connections?: Connections;
  /** Code from other providers, for the whole website or chosen pages. */
  code?: Snippet[];
  /** The cookie banner. It shows only when a connected service or custom code needs permission. */
  banner?: Banner;
  /** How forms work on a server away from Contentera. */
  forms?: FormReach;
  /** Visitors can install the website, and it works without a connection. */
  app?: App;
  theme?: Theme;
  /** An installed theme with its own code. `theme` has its colors and fonts, which the owner can change. */
  package?: SitePackage;
  widgets?: { name: string; block: Block }[];
  pages: WebPage[];
};
export function section(kind: Kind, heading: string = kind): Block {
  return {
    kind,
    heading,
    text:
      kind === 'HTML and CSS'
        ? '<style>.note{padding:24px;background:#183c33;color:white;border-radius:12px}</style><section class="note"><strong>Studio notes</strong><p>Make this your own.</p></section>'
        : kind === 'Animated drawing'
        ? sample
        : kind === 'Hero'
          ? 'A local guide to quiet streets and riverside walks.'
          : kind === 'Flash banner'
            ? 'Free delivery this week.'
            : kind === 'Popup'
              ? 'Leave with a small gift: 10% off your first visit.'
              : '',
    color: kind === 'Hero' ? '#fcf1dd' : kind === 'Newsletter' ? '#194b40' : '#ffffff',
    ...(initial(kind) ? { settings: initial(kind) } : {}),
    image: ''
  };
}
export function makePage(name: string, path: string, i: number, id = crypto.randomUUID() as string): WebPage {
  return {
    id,
    name,
    path,
    x: i === 0 ? 0 : 410 + ((i - 1) % 2) * 410,
    y: i === 0 ? 139 : Math.floor((i - 1) / 2) * 280,
    links: [],
    grids: migrate([section('Hero')]),
    blocks: [section('Hero', name)]
  };
}
export function starter(): Site {
  const pages = ['Home', 'Travel guides', 'Article', 'Newsletter', 'Thank you'].map((n, i) =>
    makePage(n, ['/', '/guides', '/story', '/newsletter', '/thanks'][i], i)
  );
  pages[0].blocks[0].heading = 'Kyoto, slowly.';
  pages[0].blocks.push(section('Articles', 'Notes from Kyoto'), section('Newsletter', 'Letters from Kyoto'));
  pages[1].blocks.push(section('Articles', 'Recent stories'));
  pages[2].blocks.push(section('Text', 'A day by the river'));
  pages[3].blocks[0].text = 'Follow the link to see a sample confirmation page. No email is collected.';
  pages[4].blocks[0].text = 'Thanks for visiting.';
  pages[0].links = [
    { label: 'Explore guides', to: pages[1].id },
    { label: 'Subscribe', to: pages[3].id }
  ];
  pages[1].links = [{ label: 'Read article', to: pages[2].id }];
  pages[3].links = [{ label: 'Continue', to: pages[4].id }];
  return parseSite({ version: 1, pages });
}
function check(ok: unknown, message: string): asserts ok {
  if (!ok) throw new Error(message);
}
function str(v: unknown, max = 120, optional = false): asserts v is string {
  check(
    typeof v === 'string' && v.length <= max && (optional || v.trim()),
    'Enter text up to ' + max + ' characters.'
  );
}
function list(v: unknown, max: number): unknown[] {
  check(Array.isArray(v) && v.length <= max, 'Expected a list with at most ' + max + ' entries.');
  return v;
}
function record(v: unknown): Record<string, unknown> {
  check(v !== null && typeof v === 'object' && !Array.isArray(v), 'Invalid document.');
  return v as Record<string, unknown>;
}
export function parseBlock(raw: unknown): Block {
  const { kind, heading, text, color, image } = record(raw);
  check(kinds.includes(kind as Kind), 'Unknown section.');
  str(heading, 240);
  str(text, 12000, true);
  if (kind === 'HTML and CSS') staticDocument(text);
  if (kind === 'Animated drawing') drawing(text);
  str(color, 7);
  str(image, 80, true);
  check(/^#[0-9a-f]{6}$/i.test(color), 'Choose a valid color.');
  check(!image || /^[a-z0-9_-]+$/i.test(image), 'Use a library image.');
  const action = record(raw).action;
  const responsive = parseResponsive(record(raw).responsive);
  const typography = parseType(record(raw).typography);
  const nodeId = record(raw).nodeId;
  if (nodeId !== undefined)
    check(typeof nodeId === 'string' && /^[a-z0-9_-]{1,90}$/i.test(nodeId), 'Invalid widget identifier.');
  const buttons = parseActions(record(raw).buttons);
  const motions = parseMotions(record(raw).motions);
  const show = parseRules(record(raw).show);
  const code = parseCode(record(raw).code, kind as string);
  const events = parseSignals(record(raw).events);
  const fields = parseFields(record(raw).fields);
  const own = kind === 'Theme section' ? parseOwn(record(raw).own) : undefined;
  const themed = parseThemed(record(raw).themed);
  const extra = {
    ...(code ? { code } : {}),
    ...(events ? { events } : {}),
    ...(motions ? { motions } : {}),
    ...(show ? { show } : {}),
    ...(fields ? { fields } : {}),
    ...(own ? { own } : {}),
    ...(themed ? { themed } : {}),
    ...(buttons ? { buttons } : {}),
    ...(typeof nodeId === 'string' ? { nodeId } : {}),
    ...(typography ? { typography } : {}),
    ...(responsive ? { responsive } : {}),
    ...(record(raw).settings === undefined ? {} : { settings: options(record(raw).settings) })
  };

  if (kind === 'Button' && action !== undefined) {
    check(typeof action === 'number' && Number.isInteger(action) && action >= 0, 'Invalid button action.');
    return { kind, heading, text, color, image, action, ...extra };
  }
  return { kind: kind as Kind, heading, text, color, image, ...extra };
}
export function parseSite(raw: unknown): Site {
  const site = record(raw);
  check(
    site.version === 1 ||
      site.version === 2 ||
      site.version === 3 ||
      site.version === 4 ||
      site.version === 5 ||
      site.version === 6 ||
      site.version === 7 ||
      site.version === 8 ||
      site.version === 9 ||
      site.version === 10 ||
      site.version === 11 ||
      site.version === 12 ||
      site.version === 13 ||
      site.version === 14 ||
      site.version === 15 ||
      site.version === 16 ||
      site.version === 17 ||
      site.version === 18 ||
      site.version === 19 ||
      site.version === 20 ||
      site.version === 21 ||
      site.version === 22 ||
      site.version === 23 ||
      site.version === 24 ||
      site.version === 25 ||
      site.version === 26,
    'Unsupported website format.'
  );
  const ids = new Set<string>(),
    paths = new Set<string>();
  const pages = list(site.pages, 50).map((value) => {
    const { id, name, path, x, y, links, blocks } = record(value);
    const seo = parsePageSeo(record(value).seo);
    const entries = parseEntries(record(value).entries);
    str(id, 80);
    str(name, 64);
    str(path, 180);
    check(/^[a-z0-9_-]+$/i.test(id) && !ids.has(id), 'Invalid or duplicate page ID.');
    check(
      (path === '/' || /^\/[a-z0-9-]+(?:\/[a-z0-9-]+)*$/.test(path)) && !paths.has(path),
      'Choose a unique lowercase path, such as /about.'
    );
    check(
      typeof x === 'number' && typeof y === 'number' && Math.abs(x) <= 50000 && Math.abs(y) <= 50000,
      'Invalid page position.'
    );
    ids.add(id);
    paths.add(path);
    const parts = list(blocks, 120).map(parseBlock);
    for (const b of parts)
      if (b.action !== undefined) check(b.action < list(links, 16).length, 'Choose an existing action.');
    check(parts.length, 'Keep at least one section.');
    // A part that was copied to another page keeps its own words there.
    if (!entries) for (const b of parts) delete b.fields;
    return {
      id,
      name,
      path,
      x,
      y,
      ...(seo ? { seo } : {}),
      ...(entries ? { entries } : {}),
      blocks: parts,
      grids: site.version === 1 ? migrate(parts) : parseGrids(record(value).grids, parts.length),
      links: list(links, 16).map((l) => {
        const { label, to } = record(l);
        str(label, 60);
        str(to, 80);
        return { label, to };
      })
    };
  });
  check(pages[0]?.path === '/', 'The first page must use the home path /.');
  check(!pages[0].entries, 'The home page cannot be a content page.');
  // A page that was removed is no list any more.
  for (const { entries } of pages)
    if (entries?.list && !pages.some((p) => p.id === entries.list && !p.entries)) {
      delete entries.list;
      delete entries.topics;
    }
  for (const b of pages.flatMap((p) => p.blocks))
    if (b.settings?.of && !pages.some((p) => p.id === b.settings!.of && p.entries)) delete b.settings.of;
  for (const p of pages)
    for (const link of p.links)
      check(ids.has(link.to) && p.id !== link.to, 'Choose an existing destination on another page.');
  for (const p of pages)
    for (const a of p.blocks.flatMap((b) => b.buttons ?? []))
      if (a.kind === 'page')
        check(ids.has(a.to) && p.id !== a.to, 'Choose an existing page for each button.');
  const result: Site = { version: 2, pages };
  if (site.widgets !== undefined) {
    const names = new Set<string>();
    const widgets = list(site.widgets, 60).map((w) => {
      const { name, block } = record(w);
      str(name, 48);
      const key = name.trim().toLowerCase();
      check(!names.has(key), 'Choose a unique widget name.');
      names.add(key);
      const template = parseBlock(block);
      delete template.action;
      delete template.fields;
      if (template.buttons)
        template.buttons = template.buttons.filter((a) => a.kind !== 'page' && a.kind !== 'section');
      if (template.settings) {
        delete template.settings.shared;
        delete template.settings.revision;
        delete template.settings.of;
      }
      return { name: name.trim(), block: template };
    });
    if (widgets.length) result.widgets = widgets;
  }
  if (site.theme !== undefined) result.theme = theme(site.theme);
  checkFonts(
    result.theme,
    [...pages.flatMap((p) => p.blocks), ...(result.widgets ?? []).map((w) => w.block)].flatMap((b) =>
      Object.values(b.typography ?? {}).map((f) => f.font)
    )
  );
  if (site.engine !== undefined) {
    check(site.engine === 'astro', 'Choose an available website engine.');
    result.engine = 'astro';
  }
  const pack = parsePackage(site.package, theme);
  if (pack) {
    check(result.engine, 'Themes need the Astro engine.');
    check(result.theme?.look, 'Themes need the new website design.');
    result.package = pack;
  }
  check(result.engine || !pages.some((p) => p.entries), 'Content pages need the Astro engine.');
  const seo = parseSiteSeo(site.seo);
  if (seo) result.seo = seo;
  if (site.visits === true) result.visits = true;
  const connections = parseConnections(site.connections);
  if (connections) result.connections = connections;
  const code = parseSnippets(site.code, new Set(pages.map((p) => p.id)));
  if (code) result.code = code;
  const banner = parseBanner(site.banner, ids);
  if (banner) result.banner = banner;
  const forms = parseReach(site.forms);
  if (forms) result.forms = forms;
  const app = parseApp(site.app, pages);
  if (app) result.app = app;
  // Prevent older editors from silently discarding templates on save.
  if (result.widgets || pages.some((p) => p.grids.some((g) => g.children))) result.version = 3;
  if (
    result.theme ||
    [...pages.flatMap((p) => p.blocks), ...(result.widgets ?? []).map((w) => w.block)].some(
      (b) => b.settings || !legacy.includes(b.kind)
    )
  )
    result.version = 4;
  if (
    pages.some(
      (p) => p.blocks.some((b) => b.responsive) || rows(p.grids).some(({ grid }) => grid.Tablet || grid.Phone)
    ) ||
    result.widgets?.some((w) => w.block.responsive)
  )
    result.version = 5;
  if (
    [...pages.flatMap((p) => p.blocks), ...(result.widgets ?? []).map((w) => w.block)].some(
      (b) => b.typography || Object.values(b.responsive ?? {}).some((a) => a.width !== undefined || a.padding)
    )
  )
    result.version = 6;
  if (pages.some((p) => p.blocks.some((b) => b.nodeId))) result.version = 7;
  if (
    result.theme?.look ||
    pages.some((p) => p.grids.some((g) => g.band) || p.blocks.some((b) => b.buttons)) ||
    result.widgets?.some((w) => w.block.buttons)
  )
    result.version = 8;
  if (seo || pages.some((p) => p.seo)) result.version = 9;
  if ([...pages.flatMap((p) => p.blocks), ...(result.widgets ?? []).map((w) => w.block)].some(isRecent))
    result.version = 10;
  if (
    result.visits ||
    [...pages.flatMap((p) => p.blocks), ...(result.widgets ?? []).map((w) => w.block)].some(
      (b) => b.motions || b.show
    )
  )
    result.version = 11;
  if ([...pages.flatMap((p) => p.blocks), ...(result.widgets ?? []).map((w) => w.block)].some(isLatest))
    result.version = 12;
  if (result.theme?.grow !== undefined) result.version = 13;
  if (pages.some((p) => p.grids.some((g) => g.free))) result.version = 14;
  if (
    [...pages.flatMap((p) => p.blocks), ...(result.widgets ?? []).map((w) => w.block)].some(
      (b) => b.kind === 'Animated drawing'
    )
  )
    result.version = 15;
  if (connections || banner) result.version = 16;
  if (result.theme?.fonts || result.theme?.text) result.version = 17;
  if (
    result.forms ||
    [...pages.flatMap((p) => p.blocks), ...(result.widgets ?? []).map((w) => w.block)].some((b) => b.settings?.questions)
  )
    result.version = 18;
  if (code) result.version = 19;
  if (result.engine) result.version = 20;
  if (pages.some((p) => p.entries || p.blocks.some((b) => b.kind === 'Entry list'))) result.version = 21;
  if (
    [...pages.flatMap((p) => p.blocks), ...(result.widgets ?? []).map((w) => w.block)].some(
      (b) => b.code || b.events || b.kind === 'Code'
    )
  )
    result.version = 22;
  if (app) result.version = 23;
  if (
    pack ||
    [...pages.flatMap((p) => p.blocks), ...(result.widgets ?? []).map((w) => w.block)].some(
      (b) => b.themed || b.kind === 'Theme section'
    )
  )
    result.version = 24;
  if (
    result.theme?.mode ||
    result.theme?.dark ||
    result.theme?.buttons ||
    pack?.settings ||
    [...pages.flatMap((p) => p.blocks), ...(result.widgets ?? []).map((w) => w.block)].some((b) => b.settings?.darkImage)
  )
    result.version = 25;
  if (pack?.scripts) result.version = 26;
  check(
    new TextEncoder().encode(JSON.stringify(result)).length < 800000,
    'Website exceeds 800 KB. Shorten the page content.'
  );
  return result;
}
// Upgrade on edit/save only. Reordered blocks keep their identity and copies get fresh IDs.
export function editableSite(input: Site): Site {
  const draft: Site = { ...input, pages: JSON.parse(JSON.stringify(input.pages)) };
  prune(draft.pages);
  const site = parseSite(draft);
  const seen = new Set<string>();
  for (const page of site.pages)
    for (const block of page.blocks) {
      if (!block.nodeId || seen.has(block.nodeId)) block.nodeId = crypto.randomUUID();
      seen.add(block.nodeId);
    }
  return parseSite(site);
}
export function unreachable(site: Site) {
  const seen = new Set<string>();
  function visit(p: WebPage) {
    if (seen.has(p.id)) return;
    seen.add(p.id);
    for (const l of p.links) visit(site.pages.find((v) => v.id === l.to)!);
    for (const a of p.blocks.flatMap((b) => b.buttons ?? []))
      if (a.kind === 'page') visit(site.pages.find((v) => v.id === a.to)!);
    // A list leads to its entries, and a content page to its list.
    for (const q of site.pages)
      if (p.entries?.list === q.id || p.blocks.some((b) => b.settings?.of === q.id)) visit(q);
  }
  visit(site.pages[0]);
  return site.pages.filter((p) => !seen.has(p.id));
}
export function summary(a: Site, b: Site) {
  const changes: string[] = [];
  if (JSON.stringify(a.theme) !== JSON.stringify(b.theme)) changes.push('Update site theme');
  if (JSON.stringify(a.seo) !== JSON.stringify(b.seo)) changes.push('Update site search and sharing');
  if (a.package?.id !== b.package?.id || a.package?.version !== b.package?.version)
    changes.push('Use the theme ' + (b.package ? b.package.name + ' ' + b.package.version : 'Standard'));
  if (JSON.stringify(a.package?.settings) !== JSON.stringify(b.package?.settings) && a.package?.id === b.package?.id) changes.push('Update theme settings');
  const scripts = (s: Site) => JSON.stringify(Object.entries(s.package?.scripts ?? {}).map(([file, { digest }]) => [s.package!.id, file, digest]));
  if (scripts(a) !== scripts(b)) changes.push(b.package?.scripts ? 'Change which scripts of the theme run' : 'Turn off the scripts of the theme');
  if (a.engine !== b.engine) changes.push('Build the website with ' + (b.engine ? 'Astro' : 'Svelte'));
  if (a.visits !== b.visits)
    changes.push(b.visits ? 'Remember returning visitors' : 'Stop remembering returning visitors');
  if (JSON.stringify(a.connections) !== JSON.stringify(b.connections)) changes.push('Update connections');
  if (JSON.stringify(a.code) !== JSON.stringify(b.code)) changes.push('Update custom code');
  if (JSON.stringify(a.banner) !== JSON.stringify(b.banner)) changes.push('Update cookie banner');
  if (JSON.stringify(a.app) !== JSON.stringify(b.app))
    changes.push(b.app ? (a.app ? 'Update the app' : 'Let visitors install the website') : 'Turn off the app');
  if (JSON.stringify(a.widgets) !== JSON.stringify(b.widgets)) changes.push('Update saved widgets');
  for (const p of b.pages) {
    const prev = a.pages.find((v) => v.id === p.id);
    if (!prev) {
      changes.push('Add ' + p.name + ' at ' + p.path);
      continue;
    }
    if (prev.name !== p.name || prev.path !== p.path)
      changes.push('Rename or move ' + prev.name + ' to ' + p.name + ' (' + p.path + ')');
    if (JSON.stringify(prev.links) !== JSON.stringify(p.links))
      changes.push(
        p.name +
          ' links → ' +
          (p.links.map((l) => l.label + ' (' + b.pages.find((t) => t.id === l.to)?.name + ')').join(', ') ||
            'none')
      );
    if (JSON.stringify(prev.seo) !== JSON.stringify(p.seo))
      changes.push('Update search and sharing for ' + p.name);
    if (JSON.stringify(prev.entries) !== JSON.stringify(p.entries)) changes.push('Change the setup of ' + p.name);
    if (JSON.stringify(prev.grids) !== JSON.stringify(p.grids)) changes.push('Change layout on ' + p.name);
    if (JSON.stringify(prev.blocks) !== JSON.stringify(p.blocks)) changes.push('Edit sections on ' + p.name);
    if (prev.x !== p.x || prev.y !== p.y) changes.push('Reposition ' + p.name);
  }
  for (const p of a.pages) if (!b.pages.some((v) => v.id === p.id)) changes.push('Remove ' + p.name);
  return changes;
}

// Only take presentation content from a model. The editor supplies media,
// link targets and collection bindings after the user reviews the proposal.
export function generated(input: unknown): Block {
  const raw = record(input);
  const kind = kinds.find((k) => k.toLowerCase() === String(raw.kind).trim().toLowerCase());
  check(
    kind && !manual.includes(kind), 'Ask for a built-in widget such as Features or Pricing.');
  const base = section(kind);
  const settings = base.settings;
  const entries = (raw.settings as Options | undefined)?.entries;
  if (settings?.entries && Array.isArray(entries) && entries.length) {
    settings.entries = entries.map((e) => ({ label: e.label, detail: e.detail ?? '', url: '', image: '' }));
  }
  const color = String(raw.color ?? '')
    .trim()
    .replace(/^#/, '');
  return parseBlock({
    ...base,
    heading: raw.heading || base.heading,
    text: raw.text ?? base.text,
    color: /^[a-f0-9]{6}$/i.test(color) ? '#' + color : base.color
  });
}
