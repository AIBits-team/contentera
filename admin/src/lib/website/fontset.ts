import type { CreateCollectionInput } from '../api/types';

export type FontKind = 'sans-serif' | 'serif' | 'cursive' | 'monospace';
/** One saved file. A flexible font covers a range of thicknesses, such as "100 900". */
export type FontFile = { id: string; weight: string };
/** A font that the owner added to a website. The files are entries of the font collection. */
export type SiteFont = {
  name: string;
  kind: FontKind;
  files: FontFile[];
  /** Shows the letters that the font does not have. */
  fallback?: string;
};
/** Heading and body fonts are `theme.font` and `theme.body`. The other styles follow them unless they have their own. */
export type TextStyle = {
  font?: string;
  weight?: number;
  /** Pixels on a desktop and on a phone. A tablet gets a size between them. */
  size?: number;
  phone?: number;
  /** Line height in percent of the text size */
  line?: number;
  /** Letter spacing in thousandths of the text size */
  spacing?: number;
};
export const textStyles = {
  title: 'Page title',
  heading: 'Heading',
  subheading: 'Subheading',
  body: 'Body text',
  small: 'Small text'
} as const;
export type StyleName = keyof typeof textStyles;
export type TextStyles = Partial<Record<StyleName, TextStyle>>;
export const styleRanges = {
  weight: [100, 900],
  size: [10, 200],
  phone: [10, 120],
  line: [80, 240],
  spacing: [-100, 300]
} as const;
/** What a page shows without a text style, in pixels for a 1280 pixel window and for a phone. */
export const usual: Record<StyleName, { size: number; phone: number; line: number; spacing: number }> = {
  title: { size: 77, phone: 38, line: 104, spacing: -20 },
  heading: { size: 43, phone: 28, line: 110, spacing: -20 },
  subheading: { size: 21, phone: 21, line: 125, spacing: 0 },
  body: { size: 17, phone: 17, line: 160, spacing: 0 },
  small: { size: 14, phone: 14, line: 150, spacing: 0 }
};
export const weightNames: Record<number, string> = {
  100: 'Thin',
  200: 'Extra light',
  300: 'Light',
  400: 'Regular',
  500: 'Medium',
  600: 'Semibold',
  700: 'Bold',
  800: 'Extra bold',
  900: 'Black'
};

// Open-licence fonts served from the site itself. All cover Latin and Vietnamese.
export const webfonts: Record<string, 'sans-serif' | 'serif'> = {
  Inter: 'sans-serif',
  Manrope: 'sans-serif',
  'Space Grotesk': 'sans-serif',
  'Plus Jakarta Sans': 'sans-serif',
  Montserrat: 'sans-serif',
  Lexend: 'sans-serif',
  Lora: 'serif',
  'Playfair Display': 'serif',
  Fraunces: 'serif',
  'Source Serif 4': 'serif'
};
const flexible: Record<string, [number, number]> = {
  Inter: [100, 900],
  Manrope: [200, 800],
  'Space Grotesk': [300, 700],
  'Plus Jakarta Sans': [200, 800],
  Montserrat: [100, 900],
  Lexend: [100, 900],
  Lora: [400, 700],
  'Playfair Display': [400, 900],
  Fraunces: [100, 900],
  'Source Serif 4': [200, 900]
};
export const fonts = ['Georgia', 'system-ui', 'Arial', 'Verdana', 'monospace', ...Object.keys(webfonts)];
/** Every font a website can use: the built-in ones and those the owner added. */
export const available = (own: SiteFont[] = []) => [...own.map((f) => f.name), ...fonts];

export function fontStack(name: string, fallback = false, own: SiteFont[] = []): string {
  const added = own.find((f) => f.name === name);
  if (added)
    return "'" + name + "', " + (added.fallback ? fontStack(added.fallback, true) : added.kind);
  if (webfonts[name]) return "'" + name + " Variable', " + webfonts[name];
  // A device without the font falls back to one of the same style in the new design.
  return fallback && name !== 'monospace' ? name + ', ' + (name === 'Georgia' ? 'serif' : 'sans-serif') : name;
}
const isSerif = (name: string, own: SiteFont[]) =>
  name === 'Georgia' || webfonts[name] === 'serif' || own.some((f) => f.name === name && f.kind === 'serif');
/** The thicknesses a font really has, so the browser never fakes one. */
export function weightsOf(name: string, own: SiteFont[] = []): number[] {
  const added = own.find((f) => f.name === name);
  const spans = added
    ? added.files.map((f) => f.weight.split(' ').map(Number))
    : flexible[name]
      ? [flexible[name]]
      : [[400], [700]];
  return Object.keys(weightNames)
    .map(Number)
    .filter((w) => spans.some(([from, to = from]) => w >= from && w <= to));
}
const nearest = (wanted: number, weights: number[]) =>
  weights.reduce((best, w) => (Math.abs(w - wanted) < Math.abs(best - wanted) ? w : best), weights[0] ?? wanted);
/** The thickness of headings without a choice of the owner. */
export function usualWeight(name: string, own: SiteFont[] = []) {
  const wanted = isSerif(name, own) ? 500 : 700;
  return own.some((f) => f.name === name) ? nearest(wanted, weightsOf(name, own)) : wanted;
}

type ThemeFonts = { font: string; body?: string; scale?: number; fonts?: SiteFont[]; text?: TextStyles };
/** The font and thickness that a text style shows, with everything it takes from the others. */
export function resolved(theme: ThemeFonts, key: StyleName) {
  const own = theme.fonts ?? [];
  const text = theme.text ?? {};
  const base = key === 'body' || key === 'small' ? (theme.body ?? 'system-ui') : theme.font;
  const font = text[key]?.font ?? base;
  const weight =
    text[key]?.weight ??
    (key === 'body' || key === 'small'
      ? 400
      : font === base && text.heading?.weight
        ? text.heading.weight
        : usualWeight(font, own));
  const factor = key === 'small' ? 1 : (theme.scale ?? 100) / 100;
  const normal = {
    ...usual[key],
    size: Math.round(usual[key].size * factor),
    phone: Math.round(usual[key].phone * factor)
  };
  const size = text[key]?.size ?? normal.size;
  return {
    font,
    weight,
    size,
    phone: text[key]?.phone ?? (text[key]?.size ? Math.min(size, normal.phone) : normal.phone),
    line: text[key]?.line ?? normal.line,
    spacing: text[key]?.spacing ?? normal.spacing
  };
}
/** CSS variables for the text styles of the new design. Without a choice there are none, so nothing changes. */
export function textVariables(theme: ThemeFonts): string | undefined {
  const own = theme.fonts ?? [];
  const list: string[] = [];
  for (const key of Object.keys(textStyles) as StyleName[]) {
    const style = theme.text?.[key];
    if (!style) continue;
    const all = resolved(theme, key);
    const set = (name: string, value: string | number) => list.push('--' + key + '-' + name + ':' + value);
    if (style.font) set('font', fontStack(style.font, true, own));
    // A style with its own font also needs the thickness that suits that font.
    if (style.weight || style.font) set('weight', all.weight);
    if (style.size) {
      set('large', style.size + 'px');
      set('middle', Math.round((all.size + all.phone) / 2) + 'px');
      set('compact', all.phone + 'px');
      // Paragraphs are a little larger than the rest of the text unless the owner chose the size.
      if (key === 'body') list.push('--copy:1em');
    }
    if (style.line) set('line', style.line / 100);
    if (style.spacing !== undefined) set('spacing', style.spacing / 1000 + 'em');
  }
  return list.length ? list.join(';') : undefined;
}
/** Names of the fonts that a page needs, with the ones that fill in missing letters. */
export function usedFonts(theme: ThemeFonts | undefined, more: (string | undefined)[] = []) {
  const names = new Set<string>();
  const texts = Object.values(theme?.text ?? {}).map((s) => s.font);
  for (const name of [theme?.font, theme?.body, ...texts, ...more]) if (name) names.add(name);
  for (const f of theme?.fonts ?? []) if (names.has(f.name) && f.fallback) names.add(f.fallback);
  return [...names];
}

const safeName = /^[\p{L}\p{N}](?:[\p{L}\p{N} _.-]{0,38}[\p{L}\p{N}])?$/u;
export function fontName(value: unknown): string {
  const name = typeof value === 'string' ? value.trim().replace(/\s+/g, ' ') : '';
  if (!safeName.test(name)) throw Error('Name the font with letters and numbers, up to 40 characters.');
  if (fonts.some((f) => f.toLowerCase() === name.toLowerCase()))
    throw Error(name + ' is already part of every website.');
  return name;
}
/** A thickness such as "400", or the range of a flexible font such as "100 900". */
export const weightPattern = /^[1-9]\d{0,2}( [1-9]\d{0,2})?$/;
export const maxFonts = 12;
function rec(value: unknown, message: string) {
  if (!value || typeof value !== 'object' || Array.isArray(value)) throw Error(message);
  return value as Record<string, unknown>;
}
export function parseFonts(raw: unknown): SiteFont[] | undefined {
  if (raw === undefined) return;
  if (!Array.isArray(raw) || raw.length > maxFonts) throw Error('Add up to ' + maxFonts + ' fonts.');
  const seen = new Set<string>();
  const list = raw.map((value): SiteFont => {
    const data = rec(value, 'Invalid font.');
    const name = fontName(data.name);
    if (seen.has(name.toLowerCase())) throw Error('A font named ' + name + ' is already added.');
    seen.add(name.toLowerCase());
    if (!['sans-serif', 'serif', 'cursive', 'monospace'].includes(data.kind as string)) throw Error('Invalid font style.');
    if (!Array.isArray(data.files) || !data.files.length || data.files.length > 9)
      throw Error('A font has one to nine files.');
    const files = data.files.map((f) => {
      const { id, weight } = rec(f, 'Invalid font file.');
      if (typeof id !== 'string' || !/^[a-z0-9_-]{1,80}$/i.test(id)) throw Error('Invalid font file.');
      if (typeof weight !== 'string' || !weightPattern.test(weight)) throw Error('Invalid font thickness.');
      return { id, weight };
    });
    if (data.fallback !== undefined && !fonts.includes(data.fallback as string))
      throw Error('Choose a built-in font for missing letters.');
    return {
      name,
      kind: data.kind as FontKind,
      files,
      ...(data.fallback ? { fallback: data.fallback as string } : {})
    };
  });
  return list.length ? list : undefined;
}
export function parseTextStyles(raw: unknown): TextStyles | undefined {
  if (raw === undefined) return;
  const data = rec(raw, 'Invalid text styles.');
  const result: TextStyles = {};
  for (const key of Object.keys(textStyles) as StyleName[]) {
    if (data[key] === undefined) continue;
    const from = rec(data[key], 'Invalid text style.');
    const style: TextStyle = {};
    if (from.font !== undefined) {
      if (key === 'heading' || key === 'body') throw Error('Heading and body fonts belong to the theme.');
      if (typeof from.font !== 'string') throw Error('Choose a supported font.');
      style.font = from.font;
    }
    for (const field of Object.keys(styleRanges) as (keyof typeof styleRanges)[]) {
      const value = from[field];
      const [min, max] = styleRanges[field];
      if (value === undefined) continue;
      if (typeof value !== 'number' || !Number.isInteger(value) || value < min || value > max)
        throw Error('Choose a value between ' + min + ' and ' + max + '.');
      style[field] = value;
    }
    if (Object.keys(style).length) result[key] = style;
  }
  return Object.keys(result).length ? result : undefined;
}
/** Stops a document that names a font which neither ships with every website nor was added to this one. */
export function checkFonts(theme: ThemeFonts | undefined, more: (string | undefined)[]) {
  const known = available(theme?.fonts);
  for (const name of usedFonts(theme, more)) if (!known.includes(name)) throw Error('Choose a supported font.');
}

/** Font files, shared by all websites. */
export const fontLibrary = 'studio_fonts';
export const fontCollection: CreateCollectionInput = {
  name: fontLibrary,
  display_name: 'Website fonts',
  show_in_menu: false, // people manage it in Website Studio
  description: 'Font files for Website Studio, one entry for each file. Visitors need Read access to see the fonts.',
  fields: [
    { name: 'family', type: 'string' },
    { name: 'kind', type: 'string' },
    { name: 'weight', type: 'string' },
    { name: 'origin', type: 'string' },
    { name: 'vietnamese', type: 'boolean' },
    { name: 'licence', type: 'text', nullable: true },
    { name: 'parts', type: 'json' }
  ]
};
/** A file, or one group of letters of it as the font library ships them. `data` is base64. */
export type FontPart = { data: string; range?: string };
/** Give every text that uses a font another one. The font itself leaves the website. */
export function replaceFont<T extends { theme?: ThemeFonts; pages: { blocks: Lettered[] }[]; widgets?: { block: Lettered }[] }>(
  site: T,
  name: string,
  next: string
) {
  const theme = site.theme;
  if (!theme) return;
  if (theme.font === name) theme.font = next;
  if (theme.body === name) theme.body = next;
  for (const style of Object.values(theme.text ?? {}))
    if (style.font === name) {
      style.font = next;
      delete style.weight;
    }
  for (const block of [...site.pages.flatMap((p) => p.blocks), ...(site.widgets ?? []).map((w) => w.block)])
    for (const face of Object.values(block.typography ?? {})) if (face?.font === name) face.font = next;
  theme.fonts = theme.fonts?.filter((f) => f.name !== name);
  if (!theme.fonts?.length) delete theme.fonts;
}
type Lettered = { typography?: Partial<Record<string, { font?: string }>> };
/** Whether any text of the website shows this font. */
export const inUse = (
  site: { theme?: ThemeFonts; pages: { blocks: Lettered[] }[] },
  name: string
) =>
  usedFonts(
    site.theme,
    site.pages.flatMap((p) => p.blocks).flatMap((b) => Object.values(b.typography ?? {}).map((f) => f?.font))
  ).includes(name);
