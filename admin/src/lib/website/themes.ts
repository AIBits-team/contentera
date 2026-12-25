/**
 * Themes that bring their own code (render/themes). This is what the editor and the website service both know
 * about them: the theme.json of a package, what a section of a theme gets, and how a website changes its theme.
 */
import { actionsFor, address } from './buttons';
import { defaults, legacy, ranges, type Theme } from './catalog';
import { fontName, fonts as builtIn, replaceFont, weightPattern, type FontKind, type SiteFont } from './fontset';
import { cells, remove, rows } from './grid';
import type { Block, Kind, Site, WebPage } from './site';

/** Widgets that a theme can draw. The others need scripts or content that a theme does not get. */
export const replaceable = [
  'Header', 'Logo', 'Menu', 'Footer', 'Social links', 'Heading', 'Text', 'Badge', 'Divider', 'Card', 'Button',
  'Button group', 'Image', 'Gallery', 'Caption', 'Hero', 'Features', 'Logo strip', 'Testimonials', 'Stats', 'Pricing',
  'Comparison table', 'Team', 'Timeline', 'FAQ', 'Call to action', 'Newsletter', 'Author'
] as const satisfies Kind[];
/** The kind of a section that only one theme has. */
export const ownKind = 'Theme section';
export const partNames = ['heading', 'text', 'image', 'buttons', 'entries'] as const;
/** What the owner fills in for a section, with the controls that every widget has. */
export type PartName = (typeof partNames)[number];
export type FieldValue = string | boolean;
/** A setting that only the theme has. */
export type ThemeField = { type: 'text' | 'long' | 'choice' | 'switch'; label: string; start: FieldValue; options?: string[] };
type Start = { heading?: string; text?: string; entries?: { label: string; detail: string }[] };
export type ThemeSection = {
  label: string;
  /** The widget that the section draws. Without it, the section is a widget of its own. */
  replaces?: Kind;
  parts: PartName[];
  fields: Record<string, ThemeField>;
  start?: Start;
};
type ThemeColors = { main: string; paper: string; text: string };
type ThemeFont = { name: string; kind: FontKind; files: { file: string; weight: string; letters?: string }[]; licence?: string };
export type ThemeManifest = {
  id: string;
  name: string;
  version: string;
  author: string;
  license: string;
  description: string;
  colors: ThemeColors & { dark?: ThemeColors };
  /** Settings for the whole website, which every section gets. */
  settings: Record<string, ThemeField>;
  /** Corners, spacing and shadow of the website, for a theme that wants its own. */
  shapes: { corners?: number; spacing?: number; shadow?: number };
  /** What is new in this version, in the words of the author. */
  changes: string[];
  /** A built-in font by its name, or one that the theme brings. */
  fonts: { headings?: string | ThemeFont; text?: string | ThemeFont };
  sections: Record<string, ThemeSection>;
  /** Files with code for the browser of the visitors, and what that code does. */
  scripts: Record<string, { label: string; does: string }>;
};
/** One script of an installed theme, as people review it. */
export type ThemeScript = {
  /** Its place in the theme, such as parts/Viewer.astro. */
  file: string;
  label: string;
  does: string;
  code: string;
  /** Everything that visitors load for it, in bytes. */
  size: number;
  /** Changes with the code that the author wrote. */
  digest: string;
};
/** What the document keeps about its theme. */
export type SitePackage = {
  id: string;
  version: string;
  name: string;
  /** Colors, fonts and shapes from before the website had a theme. */
  before?: Theme;
  /** The version before the last update, and the day of that update. */
  from?: { version: string; on: string };
  /** What the owner chose for the settings that the theme has for the whole website. */
  settings?: Record<string, FieldValue>;
  /** Scripts that an administrator allowed, by file. The digest names the code that this person could read. */
  scripts?: Record<string, { label: string; digest: string; on: string }>;
};
/** A section that only one theme can draw. */
export type OwnPart = { theme: string; name: string };
/** The settings of an element, by theme. They stay when the website changes to another theme. */
export type Themed = Record<string, Record<string, FieldValue>>;
/** An installed theme, as a list shows it. */
export type ThemeCard = Omit<ThemeManifest, 'fonts'> & { preview?: string; fonts: number; pictures: number; font?: string; bytes: number };
/** A theme that comes with Contentera and is not installed yet. */
export type SampleTheme = { id: string; name: string; version: string };
/** Why publishing stopped: the first section that the theme could not draw, and the pages that have it. */
export type ThemeStop = {
  name: string;
  version: string;
  title: string;
  section: string;
  node?: string;
  reason: string;
  pages: { id: string; name: string }[];
};
/** Everything that the editor needs to draw with a theme. */
export type ThemePack = {
  manifest: ThemeManifest;
  css: string;
  files: Record<string, string>;
  fonts: PackFonts;
  scripts: ThemeScript[];
  /** The files with scripts that each section uses. */
  uses: Record<string, string[]>;
};
export type PackFonts = { headings?: string; text?: string; list: SiteFont[]; items: Record<string, { parts: { data: string; range?: string }[]; licence?: string }> };

const idPattern = /^[a-z][a-z0-9-]{1,39}$/;
const versionPattern = /^\d{1,4}\.\d{1,4}\.\d{1,4}$/;
const sectionPattern = /^[A-Z][A-Za-z0-9]{0,40}$/;
const fieldPattern = /^[a-z][A-Za-z0-9]{0,30}$/;
const filePattern = /^(sections|parts|[a-z][\w-]*)(\/[\w-]+)*\.(astro|svelte)$/;
const dayPattern = /^\d{4}-\d\d-\d\d$/;
const max = { sections: 40, fields: 20, options: 12, themes: 8, scripts: 12 };
export const themeRef = (id: unknown, version: unknown) =>
  typeof id === 'string' && idPattern.test(id) && typeof version === 'string' && versionPattern.test(version);

function record(v: unknown, what: string): Record<string, unknown> {
  if (!v || typeof v !== 'object' || Array.isArray(v)) throw Error(what + ' must be an object, as in { "name": "value" }.');
  return v as Record<string, unknown>;
}
function words(v: unknown, what: string, most: number, needed = true): string {
  const text = typeof v === 'string' ? v.trim() : '';
  if ((needed && !text) || (v !== undefined && typeof v !== 'string') || text.length > most)
    throw Error(what + ' must be a text of up to ' + most + ' characters.');
  return text;
}
/** Only names that this version knows, so that a typing mistake does not go unseen. */
function only(data: Record<string, unknown>, names: readonly string[], what: string) {
  const other = Object.keys(data).find((k) => !names.includes(k));
  if (other) throw Error(what + ' cannot have "' + other.slice(0, 40) + '".');
}
function parseField(raw: unknown, what: string): ThemeField {
  const data = record(raw, what);
  only(data, ['type', 'label', 'default', 'options'], what);
  const type = data.type as ThemeField['type'];
  if (!['text', 'long', 'choice', 'switch'].includes(type)) throw Error(what + ' needs the type text, long, choice or switch.');
  const label = words(data.label, 'The label of ' + what, 60);
  if (type === 'switch') return { type, label, start: data.default === true };
  if (type !== 'choice') return { type, label, start: words(data.default, 'The default of ' + what, 2000, false) };
  if (!Array.isArray(data.options) || data.options.length < 2 || data.options.length > max.options)
    throw Error(what + ' needs 2 to ' + max.options + ' options.');
  const options = data.options.map((o) => words(o, 'An option of ' + what, 40));
  if (data.default !== undefined && !options.includes(data.default as string)) throw Error('The default of ' + what + ' must be one of its options.');
  return { type, label, options, start: (data.default as string) ?? options[0] };
}
function parseStart(raw: unknown, what: string): Start {
  const data = record(raw, what);
  only(data, ['heading', 'text', 'entries'], what);
  const start: Start = {};
  if (data.heading !== undefined) start.heading = words(data.heading, 'The heading in ' + what, 240);
  if (data.text !== undefined) start.text = words(data.text, 'The text in ' + what, 2000);
  if (data.entries !== undefined) {
    if (!Array.isArray(data.entries) || data.entries.length > 12) throw Error(what + ' can have up to 12 entries.');
    start.entries = data.entries.map((e) => {
      const { label, detail } = record(e, 'An entry in ' + what);
      return { label: words(label, 'The label of an entry in ' + what, 120), detail: words(detail, 'The detail of an entry in ' + what, 2000, false) };
    });
  }
  return start;
}
function parseFields(raw: unknown, what: string) {
  const fields = Object.entries(record(raw ?? {}, 'The ' + what));
  if (fields.length > max.fields) throw Error('There can be up to ' + max.fields + ' in the ' + what + '.');
  return Object.fromEntries(
    fields.map(([key, field]) => {
      if (!fieldPattern.test(key)) throw Error('Field names start with a small letter, as in kicker. "' + key.slice(0, 40) + '" does not.');
      return [key, parseField(field, 'The field ' + key + ' in the ' + what)];
    })
  );
}
function parseColors(raw: unknown, what: string): ThemeColors {
  const { main, paper, text } = record(raw, 'The ' + what);
  const all = { main, paper, text } as ThemeColors;
  for (const [key, value] of Object.entries(all))
    if (!/^#[0-9a-f]{6}$/i.test(String(value))) throw Error('The color ' + key + ' in the ' + what + ' must be a value such as #1f5f8b.');
  return all;
}
function parseSection(name: string, raw: unknown): ThemeSection {
  const what = 'The section ' + name;
  if (!sectionPattern.test(name)) throw Error('Section names start with a capital letter, as in FieldLog. "' + name.slice(0, 40) + '" does not.');
  const data = record(raw, what);
  only(data, ['label', 'replaces', 'parts', 'fields', 'start'], what);
  if (data.replaces !== undefined && !(replaceable as readonly unknown[]).includes(data.replaces))
    throw Error(what + ' replaces a widget that themes cannot draw. Choose one of these: ' + replaceable.join(', ') + '.');
  const parts = data.parts ?? ['heading', 'text'];
  if (!Array.isArray(parts) || !parts.every((p) => partNames.includes(p))) throw Error('The parts of ' + name + ' can be ' + partNames.join(', ') + '.');
  return {
    label: words(data.label ?? data.replaces ?? name, 'The label of ' + name, 40),
    ...(data.replaces ? { replaces: data.replaces as Kind } : {}),
    parts: partNames.filter((p) => parts.includes(p)),
    fields: parseFields(data.fields, 'fields of ' + name),
    ...(data.start ? { start: parseStart(data.start, 'The start of ' + name) } : {})
  };
}
function parseFont(raw: unknown, what: string): string | ThemeFont {
  if (typeof raw === 'string') {
    if (!builtIn.includes(raw)) throw Error(what + ' names a font that websites do not have. Bring its files, or choose one of these: ' + builtIn.join(', ') + '.');
    return raw;
  }
  const data = record(raw, what);
  only(data, ['name', 'kind', 'files', 'license'], what);
  const kind = data.kind as FontKind;
  if (!['sans-serif', 'serif', 'cursive', 'monospace'].includes(kind)) throw Error(what + ' needs the kind sans-serif, serif, cursive or monospace.');
  if (!Array.isArray(data.files) || !data.files.length || data.files.length > 24) throw Error(what + ' needs 1 to 24 files.');
  const files = data.files.map((raw) => {
    const f = record(raw, 'A file of ' + what);
    only(f, ['file', 'weight', 'letters'], 'A file of ' + what);
    const weight = words(f.weight, 'The weight of a file of ' + what, 9);
    if (!weightPattern.test(weight)) throw Error('Write the weight of a file of ' + what + ' as "400" or "200 800".');
    return { file: words(f.file, 'A file of ' + what, 200), weight, ...(f.letters ? { letters: words(f.letters, 'The letters of ' + what, 2000) } : {}) };
  });
  return { name: fontName(data.name), kind, files, ...(data.license ? { licence: words(data.license, 'The license of ' + what, 200) } : {}) };
}
function parseScripts(raw: unknown): ThemeManifest['scripts'] {
  const scripts = Object.entries(record(raw ?? {}, 'The scripts'));
  if (scripts.length > max.scripts) throw Error('A theme has up to ' + max.scripts + ' files with scripts.');
  return Object.fromEntries(
    scripts.map(([file, about]) => {
      const what = 'The script ' + file.slice(0, 80);
      if (!filePattern.test(file)) throw Error(what + ' must be an .astro or .svelte file, as in parts/Viewer.astro.');
      const data = record(about, what);
      only(data, ['label', 'does'], what);
      return [file, { label: words(data.label, 'The label of ' + file, 40), does: words(data.does, 'What ' + file + ' does', 160) }];
    })
  );
}
/** Reads a theme.json. The messages are for the author of the theme. */
export function parseManifest(raw: unknown): ThemeManifest {
  const data = record(raw, 'theme.json');
  only(data, ['id', 'name', 'version', 'author', 'license', 'description', 'changes', 'colors', 'fonts', 'shapes', 'settings', 'sections', 'scripts'], 'theme.json');
  const id = words(data.id, 'The id', 40);
  if (!idPattern.test(id)) throw Error('The id has small letters, numbers and hyphens, as in field-notes.');
  const version = words(data.version, 'The version', 14);
  if (!versionPattern.test(version)) throw Error('The version has three numbers, as in 1.2.0.');
  const colors = record(data.colors, 'The colors');
  only(colors, ['main', 'paper', 'text', 'dark'], 'The colors');
  if (colors.dark !== undefined) only(record(colors.dark, 'The dark colors'), ['main', 'paper', 'text'], 'The dark colors');
  const fonts = record(data.fonts ?? {}, 'The fonts');
  only(fonts, ['headings', 'text'], 'The fonts');
  const shapes = record(data.shapes ?? {}, 'The shapes');
  only(shapes, ['corners', 'spacing', 'shadow'], 'The shapes');
  for (const [key, [least, most]] of [['corners', ranges.radius], ['spacing', ranges.space], ['shadow', ranges.shadow]] as const) {
    const n = shapes[key] as number | undefined;
    if (n !== undefined && (!Number.isInteger(n) || n < least || n > most)) throw Error('The shape ' + key + ' must be a number from ' + least + ' to ' + most + '.');
  }
  const changes = data.changes ?? [];
  if (!Array.isArray(changes) || changes.length > 12) throw Error('The changes must be a list of up to 12 texts.');
  const sections = Object.entries(record(data.sections ?? {}, 'The sections')).map(([name, s]) => [name, parseSection(name, s)] as const);
  // Without sections, a theme is a look for the standard design: colors, fonts and shapes.
  if (sections.length > max.sections) throw Error('A theme has up to ' + max.sections + ' sections.');
  const drawn = sections.flatMap(([, s]) => s.replaces ?? []);
  const twice = drawn.find((k, i) => drawn.indexOf(k) !== i);
  if (twice) throw Error('Two sections replace the widget ' + twice + '.');
  return {
    id,
    version,
    name: words(data.name, 'The name', 40),
    author: words(data.author, 'The author', 60),
    license: words(data.license, 'The license', 60),
    description: words(data.description, 'The description', 160, false),
    changes: changes.map((c) => words(c, 'A change', 160)),
    shapes,
    colors: { ...parseColors(colors, 'colors'), ...(colors.dark ? { dark: parseColors(colors.dark, 'dark colors') } : {}) },
    settings: parseFields(data.settings, 'settings'),
    fonts: {
      ...(fonts.headings ? { headings: parseFont(fonts.headings, 'the font for headings') } : {}),
      ...(fonts.text ? { text: parseFont(fonts.text, 'the font for text') } : {})
    },
    sections: Object.fromEntries(sections),
    scripts: parseScripts(data.scripts)
  };
}

export function parsePackage(raw: unknown, theme: (v: unknown) => Theme): SitePackage | undefined {
  if (raw === undefined) return;
  const { id, version, name, before, from, settings, scripts } = record(raw, 'The website theme');
  if (!themeRef(id, version)) throw Error('Choose an installed theme.');
  const last = from === undefined ? undefined : record(from, 'The update of the theme');
  if (last && (!themeRef(id, last.version) || !dayPattern.test(String(last.on)))) throw Error('Invalid update of the theme.');
  return {
    id: id as string,
    version: version as string,
    name: words(name, 'The name of the theme', 40),
    ...(before ? { before: theme(before) } : {}),
    ...(last ? { from: { version: last.version as string, on: last.on as string } } : {}),
    ...(settings && Object.keys(settings).length ? { settings: parseValues(settings) } : {}),
    ...(scripts && Object.keys(scripts).length ? { scripts: parseAllowed(scripts) } : {})
  };
}
function parseAllowed(raw: unknown): SitePackage['scripts'] {
  const scripts = Object.entries(record(raw, 'The allowed scripts'));
  if (scripts.length > max.scripts) throw Error('Invalid scripts of the theme.');
  return Object.fromEntries(
    scripts.map(([file, about]) => {
      const { label, digest, on } = record(about, 'An allowed script');
      if (!filePattern.test(file) || !/^[a-f0-9]{64}$/.test(String(digest)) || !dayPattern.test(String(on))) throw Error('Invalid scripts of the theme.');
      return [file, { label: words(label, 'The label of ' + file, 40), digest: digest as string, on: on as string }];
    })
  );
}
function parseValues(raw: unknown) {
  const value = record(raw, 'Theme settings');
  const fields = Object.entries(value);
  if (fields.length > max.fields) throw Error('Invalid theme settings.');
  for (const [key, v] of fields)
    if (!fieldPattern.test(key) || (typeof v !== 'boolean' && (typeof v !== 'string' || v.length > 2000)))
      throw Error('Use up to 2000 characters.');
  return value as Record<string, FieldValue>;
}
export function parseThemed(raw: unknown): Themed | undefined {
  if (raw === undefined) return;
  const themes = Object.entries(record(raw, 'Theme settings')).map(([id, value]) => {
    if (!idPattern.test(id)) throw Error('Invalid theme settings.');
    return [id, parseValues(value)] as const;
  });
  if (themes.length > max.themes) throw Error('An element keeps the settings of up to ' + max.themes + ' themes.');
  const kept = themes.filter(([, fields]) => Object.keys(fields).length);
  return kept.length ? Object.fromEntries(kept) : undefined;
}
export function parseOwn(raw: unknown): OwnPart | undefined {
  if (raw === undefined) return;
  const { theme, name } = record(raw, 'A theme section');
  if (typeof theme !== 'string' || !idPattern.test(theme) || typeof name !== 'string' || !sectionPattern.test(name)) throw Error('Choose a section of the theme.');
  return { theme, name };
}

/** The section of the theme that draws this element, if there is one. */
export function sectionFor(block: Block, manifest?: ThemeManifest): { name: string; def: ThemeSection } | undefined {
  if (!manifest) return;
  const found =
    block.kind === ownKind
      ? block.own?.theme === manifest.id && Object.entries(manifest.sections).find(([name, s]) => name === block.own!.name && !s.replaces)
      : Object.entries(manifest.sections).find(([, s]) => s.replaces === block.kind);
  return found ? { name: found[0], def: found[1] } : undefined;
}
/** What the owner chose for the settings of a section, or how the theme starts. */
export function valuesFor(def: Pick<ThemeSection, 'fields'>, saved: Record<string, FieldValue> = {}) {
  return Object.fromEntries(
    Object.entries(def.fields).map(([key, f]) => {
      const value = saved[key];
      const fits = f.type === 'switch' ? typeof value === 'boolean' : typeof value === 'string' && (f.type !== 'choice' || f.options!.includes(value));
      return [key, fits ? value : f.start];
    })
  );
}
/** The element with the main heading of a page. */
export function titleAt(blocks: Block[]) {
  const first = blocks.findIndex((b) => legacy.includes(b.kind) && b.kind !== 'Button' && b.kind !== 'Image');
  return first < 0 ? blocks.findIndex((b) => b.kind === 'Entry list') : first;
}
export type Shot = { src: string; alt: string; srcset?: string };
/** What a page needs to know about a theme before it is drawn. */
export type Drawing = Pick<ThemePack, 'manifest' | 'scripts' | 'uses'>;
/** Scripts that somebody allowed on the website, with the code that they have now. */
export const allowed = (chosen: SitePackage | undefined, scripts: ThemeScript[]) =>
  scripts.filter((s) => chosen?.scripts?.[s.file]?.digest === s.digest);
/** Scripts that somebody allowed, but with other code than the theme has now. */
export const outdated = (before: SitePackage | undefined, scripts: ThemeScript[]) =>
  scripts.filter((s) => before?.scripts?.[s.file] && before.scripts[s.file].digest !== s.digest);
/** Allows these scripts of the theme on a website, and no others. */
export function allowScripts(site: Site, scripts: ThemeScript[]): Site {
  const { scripts: before, ...rest } = site.package!;
  const today = new Date().toLocaleDateString('sv');
  const list = scripts.map((s) => [s.file, { label: s.label, digest: s.digest, on: before?.[s.file]?.digest === s.digest ? before[s.file].on : today }]);
  return { ...site, package: { ...rest, ...(list.length ? { scripts: Object.fromEntries(list) } : {}) } };
}
/** What a component of a theme gets in `Astro.props`. The README of the themes explains each of them. */
export function propsOf(
  i: number,
  page: WebPage,
  { manifest, scripts, uses }: Drawing,
  { name, def }: { name: string; def: ThemeSection },
  { href, picture, site }: { href: (id: string) => string; picture: (id: string) => Shot | undefined; site: Pick<Site, 'package' | 'theme'> }
) {
  const block = page.blocks[i];
  const o = block.settings ?? {};
  const shot = (id: string, alt = ''): Shot | null => {
    const found = id ? picture(id) : undefined;
    return found ? { ...found, alt: alt || found.alt } : null;
  };
  return {
    level: i === titleAt(page.blocks) ? 1 : 2,
    heading: block.heading,
    text: block.text,
    /** Formatted text of an entry. */
    html: block.html ?? null,
    image: shot(block.image, o.alt),
    buttons: actionsFor(block, page).map((a) => ({ label: a.label, href: address(a, href), outline: !!a.outline })),
    links: page.links.map((l) => ({ label: l.label, href: href(l.to) })),
    entries: (o.entries ?? []).map((e) => ({ label: e.label, detail: e.detail, url: e.url, image: shot(e.image, e.label) })),
    columns: o.heads ?? [],
    highlight: o.pick === undefined ? null : { entry: o.pick, words: o.tag ?? '' },
    fields: valuesFor(def, block.themed?.[manifest.id]),
    settings: valuesFor({ fields: manifest.settings }, site.package?.settings),
    /** What the owner chose for the buttons of the whole website. */
    buttonStyle: site.theme?.buttons?.style ?? 'theme',
    /** The section may use its scripts. Without them it leaves out what would do nothing. */
    scripts: !!uses[name]?.length && uses[name].every((file) => allowed(site.package, scripts).some((s) => s.file === file))
  };
}
/** The elements of a page that the theme draws, with what each section gets. */
export function drawnBy(pack: Drawing, page: WebPage, links: Parameters<typeof propsOf>[4]) {
  return page.blocks.flatMap((b, i) => {
    const found = sectionFor(b, pack.manifest);
    return found ? [{ i, node: b.nodeId, name: found.name, label: found.def.label, props: propsOf(i, page, pack, found, links) }] : [];
  });
}
/** Sections that this website cannot show, because they belong to a theme that it does not use. */
export const hidden = (site: Pick<Site, 'package'>, b: Block, manifest?: ThemeManifest) =>
  b.kind === ownKind && (b.own?.theme !== site.package?.id || (!!manifest && !sectionFor(b, manifest)));
/** The page as visitors get it: without sections of other themes, and without the rows that held only those. */
export function withoutHidden(site: Pick<Site, 'package'>, page: WebPage, manifest?: ThemeManifest): WebPage {
  if (!page.blocks.some((b) => hidden(site, b, manifest))) return page;
  const copy: WebPage = JSON.parse(JSON.stringify(page));
  for (let i = copy.blocks.length - 1; i >= 0; i--)
    if (hidden(site, copy.blocks[i], manifest)) {
      const { r } = cells(copy.grids).flat().find((c) => i >= c.start && i < c.start + c.count)!;
      const { siblings, index, grid } = rows(copy.grids)[r];
      remove(copy, i);
      if (!grid.children && grid.counts.every((n) => !n) && siblings.length > 1) siblings.splice(index, 1);
    }
  return copy;
}

const themeFont = /^theme--([a-z][a-z0-9-]*?)--[a-f0-9]{12}$/;
/** The theme that a font file came with. */
export const fontTheme = (id: string) => themeFont.exec(id)?.[1];
/** Fonts that came with a theme. Their files belong to the theme, not to the workspace. */
export const fromTheme = (f: SiteFont) => f.files.some((file) => fontTheme(file.id));
/** Whether version `a` is newer than version `b`. */
export function newer(a: string, b: string) {
  const [x, y] = [a, b].map((v) => v.split('.').map(Number));
  const at = x.findIndex((n, i) => n !== y[i]);
  return at >= 0 && x[at] > y[at];
}
/** What a website keeps when it gets another look. */
export type Keep = { colors?: boolean; fonts?: boolean; shapes?: boolean };
const colorsOf = ({ accent, paper, ink, dark }: Theme) => ({ accent, paper, ink, dark });
const shapesOf = ({ radius, space, shadow, buttons }: Theme) => ({ radius, space, shadow, buttons });
/** The colors that a theme starts with. */
export const colorsFrom = ({ main: accent, paper, text: ink }: ThemeColors) => ({ accent, paper, ink });
const fontsOf = ({ font, body, text }: Theme) => ({ font, body, text });
/** The main fonts came with a theme, so they cannot stay without it. */
export const borrowed = (theme?: Theme) => !!theme?.fonts?.some((f) => fromTheme(f) && (f.name === theme.font || f.name === theme.body));
/**
 * Puts a theme on a website with the new design. Words, pictures and pages stay as they are. Another version
 * keeps the permission for the scripts that did not change.
 */
export function useTheme(input: Site, { manifest, fonts, scripts }: Pick<ThemePack, 'manifest' | 'fonts' | 'scripts'>, keep: Keep = {}): Site {
  const site: Site = JSON.parse(JSON.stringify(input));
  const now = site.theme ?? { ...defaults, look: 2 as const };
  const old = site.package;
  const same = old?.id === manifest.id;
  const before = old ? old.before : now;
  if (!same) leaveFonts(site);
  // A font that the new version no longer brings.
  else
    for (const f of (site.theme?.fonts ?? []).filter(fromTheme))
      if (!fonts.list.some((n) => n.name === f.name)) replaceFont(site, f.name, fonts.headings ?? defaults.font);
  const others = (site.theme?.fonts ?? []).filter((f) => !fromTheme(f) && !fonts.list.some((n) => n.name === f.name));
  const list = [...others, ...fonts.list];
  const { corners, spacing, shadow } = manifest.shapes;
  site.theme = {
    ...(site.theme ?? now),
    ...(same || keep.colors ? {} : { ...colorsFrom(manifest.colors), dark: manifest.colors.dark && colorsFrom(manifest.colors.dark) }),
    ...(same || keep.fonts ? {} : { font: fonts.headings ?? now.font, body: fonts.text ?? now.body, text: undefined }),
    ...(same || keep.shapes ? {} : { radius: corners ?? now.radius, space: spacing ?? now.space, shadow: shadow ?? now.shadow, buttons: undefined }),
    fonts: list.length ? list : undefined
  };
  const updated = same && newer(manifest.version, old.version);
  const from = updated ? { version: old.version, on: new Date().toLocaleDateString('sv') } : same && old.version === manifest.version ? old.from : undefined;
  site.engine = 'astro';
  site.package = { id: manifest.id, version: manifest.version, name: manifest.name, ...(before ? { before } : {}), ...(from ? { from } : {}), ...(same && old.settings ? { settings: old.settings } : {}), ...(same && old.scripts ? { scripts: old.scripts } : {}) };
  return JSON.parse(JSON.stringify(allowScripts(site, allowed(site.package, scripts))));
}
function leaveFonts(site: Site) {
  for (const f of (site.theme?.fonts ?? []).filter(fromTheme)) replaceFont(site, f.name, site.package?.before?.font ?? defaults.font);
}
/** Back to the standard design, with the colors, fonts and shapes from before the theme, or those of a ready-made look. */
export function useStandard(input: Site, keep: Keep = {}, look?: Theme): Site {
  const site: Site = JSON.parse(JSON.stringify(input));
  const now = site.theme;
  const stay = !borrowed(now);
  leaveFonts(site);
  const kept = site.theme?.fonts ?? [];
  if (site.package?.before) {
    // Fonts that the owner added since stay on the website.
    const names = site.package.before.fonts?.map((f) => f.name) ?? [];
    const fonts = [...(site.package.before.fonts ?? []), ...kept.filter((f) => !names.includes(f.name) && !fromTheme(f))];
    site.theme = { ...site.package.before, ...(fonts.length ? { fonts } : {}) };
  }
  delete site.package;
  if (look) site.theme = { ...(site.theme ?? defaults), ...colorsOf(look), ...shapesOf(look), font: look.font };
  if (now && site.theme) {
    if (keep.colors) Object.assign(site.theme, colorsOf(now));
    if (keep.fonts && stay) Object.assign(site.theme, fontsOf(now));
    if (keep.shapes) Object.assign(site.theme, shapesOf(now));
    // Light and dark is about visitors, not about the look.
    site.theme.mode = now.mode;
  }
  return JSON.parse(JSON.stringify(site));
}
/** Something the owner made that the next version of the theme does not show. */
export type Loss = { /** Without it, the setting is for the whole website. */ section?: string; setting?: string; pages: string[] };
/** Settings and sections that people used and the next version no longer has. */
export function lostIn(site: Site, old: ThemeManifest, next: ThemeManifest): Loss[] {
  const found = new Map<string, Loss>();
  const was = valuesFor({ fields: old.settings }, site.package?.settings);
  const will = valuesFor({ fields: next.settings }, site.package?.settings);
  for (const [key, f] of Object.entries(old.settings))
    if (was[key] !== f.start && will[key] !== was[key]) found.set('website ' + key, { setting: f.label, pages: [] });
  for (const page of site.pages)
    for (const block of page.blocks) {
      const a = sectionFor(block, old);
      if (!a) continue;
      const b = sectionFor(block, next);
      const lose = (setting?: string) => {
        const key = a.name + ' ' + (setting ?? '');
        const loss = found.get(key) ?? { section: a.def.label, ...(setting ? { setting } : {}), pages: [] };
        if (!loss.pages.includes(page.name)) loss.pages.push(page.name);
        found.set(key, loss);
      };
      if (!b) {
        // A widget gets the standard design again. Only a section of the theme disappears.
        if (block.kind === ownKind) lose();
        continue;
      }
      const chosen = valuesFor(a.def, block.themed?.[old.id]);
      const later = valuesFor(b.def, block.themed?.[old.id]);
      for (const [key, value] of Object.entries(chosen)) {
        const f = a.def.fields[key];
        if (value !== f.start && later[key] !== value) lose(f.label);
      }
    }
  return [...found.values()];
}
/** The sections that only the theme with this ID can draw, by page. */
export const onlyIn = (site: Site, theme?: string) =>
  site.pages.flatMap((page) => page.blocks.filter((b) => b.kind === ownKind && b.own && b.own.theme === theme).map((block) => ({ page, block })));
/** A new element for a section that only the theme has. */
export function ownSection(manifest: ThemeManifest, name: string): Block {
  const { label, parts, start } = manifest.sections[name];
  return {
    kind: ownKind,
    own: { theme: manifest.id, name },
    heading: start?.heading ?? label,
    text: start?.text ?? '',
    color: '#ffffff',
    image: '',
    ...(parts.includes('entries')
      ? { settings: { entries: (start?.entries ?? [{ label: 'New item', detail: '' }]).map((e) => ({ ...e, url: '', image: '' })) } }
      : {})
  };
}
/** Page.svelte finds the theme of the website under this key, wherever Studio shows a page. */
export const packKey = Symbol('theme');

/** What the dialogs say about a theme: the widgets that it draws, and the sections that only it has. */
export function partsOf(theme: Pick<ThemeManifest, 'sections'>) {
  const all = Object.values(theme.sections);
  return { drawn: all.flatMap((s) => s.replaces ?? []) as string[], extra: all.filter((s) => !s.replaces).map((s) => s.label) };
}
/** A day from the document, such as "25 December". */
export const dayOf = (on: string) => new Date(on + 'T12:00').toLocaleDateString('en-GB', { day: 'numeric', month: 'long' });
export const count = (n: number, what: string) => n + ' ' + what + (n === 1 ? '' : 's');
/** "A", "A and B" or "A, B and C". */
export const listed = (all: string[]) => (all.length < 2 ? (all[0] ?? '') : all.slice(0, -1).join(', ') + ' and ' + all.at(-1));
