import { buttonShapes, contrast, defaults, type Theme } from './catalog';
import type { Grid } from './grid';
import type { Block } from './site';

// The redesigned output. Sites without `look` keep rendering exactly as before.
export const LOOK = 2 as const;
export function modern(theme?: Theme) {
  return theme?.look === LOOK;
}

export const tones = ['paper', 'surface', 'accent', 'ink', 'custom'] as const;
export const spaces = ['none', 'small', 'medium', 'large'] as const;
export type Tone = (typeof tones)[number];
export type Band = {
  tone?: Tone;
  color?: string;
  to?: string;
  image?: string;
  shade?: number;
  space?: (typeof spaces)[number];
  full?: boolean;
  tall?: boolean;
};
const hex = /^#[0-9a-f]{6}$/i;
export function parseBand(raw: unknown): Band | undefined {
  if (raw === undefined) return;
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) throw Error('Invalid section style.');
  const d = raw as Record<string, unknown>,
    out: Band = {};
  if (d.tone !== undefined) {
    if (!tones.includes(d.tone as Tone)) throw Error('Choose a section background.');
    out.tone = d.tone as Tone;
  }
  for (const key of ['color', 'to'] as const)
    if (d[key] !== undefined) {
      if (typeof d[key] !== 'string' || !hex.test(d[key])) throw Error('Choose a valid section color.');
      out[key] = d[key];
    }
  if (d.image !== undefined && d.image !== '') {
    if (typeof d.image !== 'string' || !/^[a-z0-9_-]{1,80}$/i.test(d.image))
      throw Error('Choose a library image.');
    out.image = d.image;
  }
  if (d.shade !== undefined) {
    // White text stays readable on any photo from 55% upwards.
    if (!Number.isInteger(d.shade) || Number(d.shade) < 55 || Number(d.shade) > 95)
      throw Error('Choose 55–95% image shade.');
    out.shade = Number(d.shade);
  }
  if (d.space !== undefined) {
    if (!spaces.includes(d.space as (typeof spaces)[number])) throw Error('Choose a section spacing.');
    out.space = d.space as Band['space'];
  }
  if (d.full === true) out.full = true;
  if (d.tall === true) out.tall = true;
  return Object.keys(out).length ? out : undefined;
}

export function mix(a: string, b: string, share: number) {
  const part = (i: number) =>
    Math.round(parseInt(a.slice(i, i + 2), 16) * (1 - share) + parseInt(b.slice(i, i + 2), 16) * share)
      .toString(16)
      .padStart(2, '0');
  return '#' + part(1) + part(3) + part(5);
}
/** The first color that reads well on every background, or the strongest one. */
export function readable(backgrounds: string[], choices: string[]) {
  const worst = (c: string) => Math.min(...backgrounds.map((b) => contrast(b, c)));
  const all = [...choices, '#ffffff', '#111111'];
  return all.find((c) => worst(c) >= 4.5) ?? all.sort((a, b) => worst(b) - worst(a))[0];
}
/** The usual dark colors for a website with these light ones. A website that is dark already keeps its own. */
export function darkColors({ accent, paper, ink }: Pick<Theme, 'accent' | 'paper' | 'ink'>) {
  if (contrast(paper, '#ffffff') > contrast(paper, '#000000')) return { accent, paper, ink };
  const dark = { accent, paper: mix(ink, '#000000', 0.35), ink: mix('#ffffff', paper, 0.6) };
  while (contrast(dark.paper, dark.ink) < 12) {
    dark.paper = mix(dark.paper, '#000000', 0.2);
    dark.ink = mix(dark.ink, '#ffffff', 0.2);
  }
  // Links and buttons have to stand out from the page and from softer sections.
  while (contrast(dark.accent, dark.paper) < 5.5) dark.accent = mix(dark.accent, '#ffffff', 0.12);
  return dark;
}
type Version = { theme: Theme; dark: boolean };
/** The one look that every visitor sees, or the light and the dark one. */
export function versions(theme: Theme): Version[] {
  const light = { theme, dark: false };
  // The first design has only one look.
  if (!theme.mode || !modern(theme)) return [light];
  const dark = { theme: { ...theme, ...(theme.dark ?? darkColors(theme)) }, dark: true };
  return theme.mode === 'dark' ? [dark] : [light, dark];
}
/** The theme with the colors that visitors see first, for places that have only one look. */
export const shown = (theme: Theme = defaults) => versions(theme)[0].theme;
/** A color for the light version and one for the dark one. The browser follows the `color-scheme` of the page. */
export const either = (light: string, dark = light) => (light === dark ? light : 'light-dark(' + light + ', ' + dark + ')');
/** The values of the theme that every part of a website reads: its pages, the cookie banner and closed boxes. */
export function basics(theme: Theme) {
  const all = versions(theme).map((v) => v.theme);
  const pick = (value: (t: Theme) => string) => either(value(all[0]), all[1] && value(all[1]));
  return {
    '--accent': pick((t) => t.accent),
    '--paper': pick((t) => t.paper),
    '--ink-base': pick((t) => t.ink),
    '--onbrand': pick((t) => (contrast(t.accent, '#ffffff') >= 4.5 ? 'white' : 'black')),
    '--round': theme.radius + 'px',
    '--button-corners': theme.buttons?.shape && buttonShapes[theme.buttons.shape]
  };
}
export type Palette = Record<'text' | 'muted' | 'card' | 'line' | 'button' | 'label', string> & {
  /** The background: one color, or the start and the end of a gradient. */
  grounds: string[];
};
/** `dark` says that `theme` has the colors of the dark version. */
export function palette(theme: Theme, band: Band = {}, dark = false): Palette {
  const surface = mix(theme.paper, theme.ink, 0.05);
  const base =
    { paper: theme.paper, surface, accent: theme.accent, ink: dark ? mix(theme.paper, '#000000', 0.45) : theme.ink, custom: band.color }[
      band.tone ?? 'paper'
    ] ?? theme.paper;
  const grounds = band.image ? ['#000000'] : band.to ? [base, band.to] : [base];
  const text = band.image ? '#ffffff' : readable(grounds, [theme.ink, theme.paper]);
  const keep = (wanted: string, on: string[], fallback: string) =>
    on.every((b) => contrast(b, wanted) >= 4.5) ? wanted : fallback;
  const ground = grounds[0];
  const card = band.tone === 'surface' ? theme.paper : mix(ground, text, 0.06);
  // Buttons need to stand out from the section, not only carry a readable label.
  const button = grounds.every((b) => contrast(b, theme.accent) >= 3) ? theme.accent : text;
  return {
    grounds: band.to ? [base, band.to] : [base],
    text,
    muted: keep(mix(text, ground, 0.25), grounds, text),
    card: contrast(card, text) >= 4.5 ? card : ground,
    line: mix(ground, text, 0.18),
    button,
    label: readable([button], [theme.paper])
  };
}
export const background = (grounds: string[]) => (grounds.length > 1 ? 'linear-gradient(135deg, ' + grounds.join(', ') + ')' : grounds[0]);
/** The colors of a section or an element, as declarations. */
export function paint(theme: Theme, band?: Band) {
  const [p, q = p] = versions(theme).map((v) => palette(v.theme, band, v.dark));
  const pick = (k: Exclude<keyof Palette, 'grounds'>) => either(p[k], q[k]);
  const text = pick('text');
  return (
    `background:${background(p.grounds.map((c, i) => either(c, q.grounds[i])))};color:${text};--fg:${text};--muted:${pick('muted')};--card:${pick('card')};` +
    `--line:${pick('line')};--brand:${pick('button')};--onbrand:${pick('label')}`
  );
}

const bars = ['Header', 'Menu', 'Logo', 'Breadcrumbs'];
/** Sensible defaults for a section, from the widgets it holds. Saved choices win. */
export function band(grid: Grid, blocks: Block[]): Band {
  const kinds = blocks.map((b) => b.kind as string);
  const only = (...allowed: string[]) => kinds.length > 0 && kinds.every((k) => allowed.includes(k));
  const covered = blocks.length === 1 && blocks[0].kind === 'Hero' && blocks[0].settings?.variant === 'cover';
  const auto: Band = covered
    ? { tone: 'surface', space: 'none', full: true }
    : only('Popup', 'Floating button', 'Section menu')
      ? { tone: 'paper', space: 'none' }
    : only('Flash banner')
      ? { tone: 'accent', space: 'none' }
      : only(...bars)
    ? { tone: 'paper', space: 'none' }
    : only('Footer', 'Social links')
      ? { tone: 'surface', space: 'small' }
      : only('Call to action', 'Newsletter')
        ? { tone: 'accent', space: 'medium' }
        : only('Hero')
          ? { tone: 'surface', space: 'medium' }
          : { tone: 'paper', space: 'medium' };
  return { ...auto, ...grid.band };
}

/** True when two sections in a row share one plain background, so a single gap is enough. */
export function joined(a: Band | undefined, b: Band) {
  const plain = (v: Band) => !v.image && !v.to && v.tone !== 'custom' && v.space !== 'none';
  return !!a && plain(a) && plain(b) && a.tone === b.tone;
}
