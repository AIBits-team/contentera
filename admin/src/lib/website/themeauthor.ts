/** What people, AI and agents need to make a theme: the rules in short, first files, and a page with every section. */
import { contrast } from './catalog';
import { row } from './grid';
import { section, starter, type Site } from './site';
import { fonts as builtIn } from './fontset';
import { ownSection, replaceable, type ThemeManifest } from './themes';

/** The colors, fonts and shapes that a theme.json can set, without its sections. */
export type Brand = {
  name: string;
  description?: string;
  colors: ThemeManifest['colors'];
  fonts: { headings?: string; text?: string };
  shapes: ThemeManifest['shapes'];
};
/** Files that hold text. The others are pictures and fonts. */
export const isText = (path: string) => /\.(astro|svelte|css|js|ts|json|svg|txt|md)$/i.test(path) || /^(LICENSE|LICENCE|README|CHANGELOG|NOTICE)$/i.test(path);
const known = /^(?:(?:[A-Za-z0-9_-]+\/){0,6}[A-Za-z0-9_-]+\.(?:astro|svelte|css|js|ts|json)|assets\/(?:[A-Za-z0-9_-]+\/)*[\w.-]+\.(?:svg|png|jpe?g|webp|woff2?|ttf|otf|txt)|preview\.(?:png|jpe?g|webp)|(?:LICEN[SC]E|README|CHANGELOG|NOTICE)(?:\.(?:md|txt))?)$/i;
/** Whether a theme can have a file with this path. */
export const canHave = (path: string) => path.length <= 200 && known.test(path);

/** "Morning Loaf" becomes morning-loaf. */
export function idFrom(name: string, taken: string[] = []) {
  const plain = name.normalize('NFD').replace(/[\u0300-\u036f]/g, '').replace(/đ/gi, 'd').toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^[^a-z]+|-+$/g, '').slice(0, 32).replace(/-+$/, '');
  const base = plain.length > 1 ? plain : 'theme';
  for (let n = 1; ; n++) {
    const id = n > 1 ? base + '-' + n : base;
    if (!taken.includes(id)) return id;
  }
}
/** The number after this one, for a version with something new. */
export function nextVersion(version: string) {
  const [major, minor] = version.split('.').map(Number);
  return minor < 9999 ? major + '.' + (minor + 1) + '.0' : major + 1 + '.0.0';
}
const written = (value: object) => JSON.stringify(value, null, 2) + '\n';
/** Changes values in the text of a theme.json. Without a value, the entry goes away. */
export function editManifest(text: string, values: Record<string, unknown>) {
  return written({ ...JSON.parse(text), ...values });
}
/** The brand as entries of theme.json. */
export const brandValues = ({ description, colors, fonts, shapes }: Brand) => ({ description: description?.slice(0, 160), colors, fonts, shapes });

/** The first files of a section. `replaces` is a widget, and without it the section is a new one. */
export function newSection(name: string, label: string, replaces?: string) {
  const parts = replaces ? undefined : ['heading', 'text', 'image', 'buttons', 'entries'];
  return {
    entry: replaces ? { replaces } : { label, parts, start: { heading: label, text: 'Words that the owner can change.' } },
    path: 'sections/' + name + '.astro',
    text: `---
const { level, heading, text, image, buttons, links, entries } = Astro.props;
const Tag = level === 1 ? 'h1' : 'h2';
---
<div class="box">
  {heading && <Tag>{heading}</Tag>}
  {text && <p>{text}</p>}
  {image && <img src={image.src} srcset={image.srcset} alt={image.alt} />}
  {links.length > 0 && <nav aria-label="Main">{links.map((l) => <a href={l.href}>{l.label}</a>)}</nav>}
  {entries.length > 0 && <ul>{entries.map((e) => <li><b>{e.label}</b> {e.detail}</li>)}</ul>}
  {buttons.map((b) => <a href={b.href}>{b.label}</a>)}
</div>
<style>
  .box { max-width: 1200px; margin: 0 auto; padding: clamp(24px, 4cqw, 64px) clamp(20px, 4cqw, 64px); color: var(--theme-text); font-family: var(--theme-font-text); }
  h1, h2 { margin: 0 0 12px; font-family: var(--theme-font-headings); font-weight: var(--theme-weight-headings); line-height: 1.12; }
  h1 { font-size: clamp(2.2rem, 1.4rem + 4cqw, 4.4rem); }
  h2 { font-size: clamp(1.6rem, 1.2rem + 1.6cqw, 2.6rem); }
  p { max-width: 62ch; margin: 0 0 16px; line-height: 1.6; }
  img { display: block; width: 100%; border-radius: var(--theme-corners); }
  nav { display: flex; flex-wrap: wrap; gap: 0 24px; }
  a { display: inline-flex; align-items: center; min-height: 44px; margin-right: 20px; color: var(--theme-main); }
</style>
`
  };
}
/** A theme without any section yet: colors, fonts and shapes for the standard design. */
export function lookFiles(id: string, author: string, brand: Brand): Record<string, string> {
  const { name } = brand;
  return { 'theme.json': written({ id, name, version: '1.0.0', author, license: 'Private', ...brandValues(brand), sections: {} }) };
}
/** A small theme with one section, for somebody who starts with nothing. */
export function blankFiles(id: string, name: string, author: string): Record<string, string> {
  const { entry, path, text } = newSection('Hero', 'Hero', 'Hero');
  const files = lookFiles(id, author, {
    name,
    colors: { main: '#0b5563', paper: '#ffffff', text: '#12262b' },
    fonts: { headings: 'Inter', text: 'Inter' },
    shapes: {}
  });
  return { 'theme.json': editManifest(files['theme.json'], { sections: { Hero: entry } }), [path]: text };
}
/** Colors of a theme that make words hard to read, in the light and the dark version. */
export function hardToRead({ colors: { dark, ...light } }: Pick<ThemeManifest, 'colors'>) {
  return [light, ...(dark ? [dark] : [])].flatMap(({ main, paper, text }, i) =>
    (
      [
        ['text', text],
        ['main', main]
      ] as const
    ).flatMap(([what, color]) => {
      const ratio = Math.floor(contrast(color, paper) * 10) / 10;
      return ratio < 4.5 ? [(i ? 'dark ' : '') + what + ' on paper has a contrast of ' + ratio + ', and needs 4.5'] : [];
    })
  );
}
/** A website with one page that has every section of the theme, filled with sample words. `open` comes first. */
export function showcase(manifest: ThemeManifest, open = ''): Site {
  const site = starter();
  const sections = Object.entries(manifest.sections).sort(([a], [b]) => Number(b === open) - Number(a === open));
  const blocks = sections.map(([name, s]) => (s.replaces ? section(s.replaces) : ownSection(manifest, name)));
  if (!blocks.length) blocks.push(section('Header', manifest.name), section('Hero'), section('Features'), section('Call to action'), section('Footer', manifest.name));
  for (const b of blocks) {
    // The same as the last time, so that Studio keeps showing a section while it is drawn again.
    b.nodeId = 'sample-' + (b.own?.name ?? b.kind).toLowerCase().replace(/[^a-z0-9]+/g, '-');
    if (b.kind === 'Header') b.heading = manifest.name;
    const title = manifest.sections[Object.keys(manifest.sections).find((n) => manifest.sections[n].replaces === b.kind) ?? '']?.start;
    if (title?.heading) b.heading = title.heading;
    if (title?.text) b.text = title.text;
  }
  const [first] = site.pages;
  return {
    ...site,
    pages: [{ ...first, name: 'All sections', blocks, grids: blocks.map(() => row([12], 1)) }, ...site.pages.slice(1)]
  };
}
/** The rules for theme code, in one text for AI and agents. The README of the website service has more. */
export const guide = `A Contentera theme is a set of files. An administrator installs it, and every website can use it.

Files
- theme.json: id, name, version, author, license, description, colors, fonts, shapes, settings, sections, scripts.
- sections/Name.astro: one file for each section in theme.json, with the same name.
- parts/*.astro: components that sections import with a relative path. parts/*.svelte only for something that visitors operate.
- styles.css: shared styles, loaded by itself.
- assets/: pictures (svg, png, jpg, webp) and fonts of the theme. Write their address as theme:assets/name.svg
- No npm packages, no import from outside the theme, no import.meta, no CSS @import, no files from other servers.

theme.json
- "colors": { "main", "paper", "text", "dark": { "main", "paper", "text" } }, values such as #1f5f8b. Text on paper and main on paper need a contrast of 4.5 or more, in both versions.
- "fonts": { "headings": "Inter", "text": "Inter" }. Built-in fonts: ${builtIn.join(', ')}.
- "shapes": { "corners": 0 to 40, "spacing": 0 to 64, "shadow": 0 to 24 }.
- "sections": { "Hero": { "replaces": "Hero", "fields": {} }, "BreadOfTheDay": { "label": "Bread of the day", "parts": ["heading", "text", "image", "buttons", "entries"], "start": { "heading": "...", "text": "...", "entries": [{ "label": "...", "detail": "..." }] } } }.
- A section replaces one of these widgets: ${replaceable.join(', ')}. Without "replaces" it is a new section with a label and parts.
- "fields" are controls for the owner: { "kicker": { "type": "text", "label": "Small line above", "default": "" } }. Types: text, long, choice (with "options": ["Right", "Left"]), switch.
- Every file with a script for visitors is named in "scripts": { "parts/Viewer.astro": { "label": "Picture viewer", "does": "Opens a picture large" } }. Prefer no scripts.

Astro.props of each section
level (1 or 2: use h1 or h2), heading, text (plain text), html (formatted text or null, use set:html), image ({ src, srcset, alt } or null), buttons ([{ label, href, outline }]), links ([{ label, href }] for menus), entries ([{ label, detail, url, image }]), columns, highlight, fields, settings, buttonStyle (theme, filled or outlined), scripts (true when its scripts may run; draw something complete without them when it is false).
Every one of them can be empty. Show only what is there, and never invent words, links, prices or pictures.

Styles
- Use the variables --theme-main, --theme-paper, --theme-text, --theme-on-main (words on the main color), --theme-font-headings, --theme-font-text, --theme-weight-headings, --theme-corners, --theme-button-corners, --theme-shadow, because the owner can change them. They have a light and a dark version by themselves, so avoid fixed colors.
- Sections stand in a container. Use @container (min-width: 700px) and cqw, never @media for widths. It must work at 320 px.
- Links and buttons are at least 44 px high, and hover, focus and headings are clear. Respect prefers-reduced-motion.
- Put <theme-switch></theme-switch> in the header, where the button for light and dark belongs.`;
