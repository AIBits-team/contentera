import { api, type Item } from '../api';
import { fontLibrary, type FontFile, type FontKind, type FontPart, type SiteFont } from './fontset';
import { delivery } from './publishing';
import { fontTheme, type ThemePack } from './themes';

/** A font of the library or one the owner uploads, before its files are saved. */
export type NewFont = {
  name: string;
  kind: FontKind;
  vietnamese: boolean;
  licence: string;
  files: { weight: string; parts: FontPart[] }[];
};
export type LibraryRow = { name: string; id: string; style: string; vietnamese: boolean; flexible: boolean };
export const styleNames: Record<string, string> = {
  s: 'Sans serif',
  r: 'Serif',
  d: 'Display',
  h: 'Handwriting',
  m: 'Monospace'
};
/** Shown first, before somebody searches. */
const favourites = [
  'Be Vietnam Pro',
  'Inter Tight',
  'Open Sans',
  'Roboto',
  'Poppins',
  'Merriweather',
  'JetBrains Mono',
  'Nunito',
  'Work Sans',
  'Raleway',
  'EB Garamond',
  'Dancing Script'
];
export async function catalog(): Promise<LibraryRow[]> {
  const rows = (await import('./font-list.json')).default as [string, string, number][];
  const list = rows.map(([name, style, flags]) => ({
    name,
    id: name.toLowerCase().replaceAll(' ', '-'),
    style,
    vietnamese: !!(flags & 1),
    flexible: !!(flags & 2)
  }));
  const rank = (r: LibraryRow) => (favourites.indexOf(r.name) + 1 || favourites.length + 1);
  return list.sort((a, b) => rank(a) - rank(b));
}
export const download = (row: LibraryRow, signal?: AbortSignal) =>
  delivery<NewFont>('', 'font', { options: { font: row.id, variable: row.flexible } }, signal);

const bytesOf = (data: string) => Uint8Array.from(atob(data), (c) => c.charCodeAt(0));
export function base64(bytes: Uint8Array) {
  let text = '';
  for (let i = 0; i < bytes.length; i += 32768) text += String.fromCharCode(...bytes.subarray(i, i + 32768));
  return btoa(text);
}
const canLoad = () => typeof FontFace !== 'undefined' && !!document.fonts;
async function register(name: string, files: { weight: string; parts: FontPart[] }[]) {
  const faces = files.flatMap(({ weight, parts }) =>
    parts.map(
      (p) => new FontFace(name, bytesOf(p.data), { weight, ...(p.range ? { unicodeRange: p.range } : {}) })
    )
  );
  await Promise.all(faces.map((f) => f.load()));
  for (const f of faces) document.fonts.add(f);
  return () => faces.forEach((f) => document.fonts.delete(f));
}
/** Show a font on this screen only, under a name that no website uses. */
export async function sample(name: string, font: Pick<NewFont, 'files'>) {
  if (canLoad()) await register(name, font.files);
}

const loaded = new Map<string, { key: string; ready: Promise<() => void> }>();
/** Load the owner's fonts for the editor and the hosted viewer. A failed one shows its replacement. */
export async function loadFonts(own: SiteFont[] | undefined, read: (id: string) => Promise<Item>) {
  if (!own?.length || !canLoad()) return;
  await Promise.all(
    own.map(async (font) => {
      const key = JSON.stringify(font.files);
      const known = loaded.get(font.name);
      if (known?.key === key) return known.ready.catch(() => undefined);
      const ready = (async () => {
        const items = await Promise.all(font.files.map((f) => read(f.id)));
        return register(
          font.name,
          items.map((item, i) => ({ weight: font.files[i].weight, parts: item.parts as FontPart[] }))
        );
      })();
      const entry = { key, ready };
      loaded.set(font.name, entry);
      try {
        await ready;
        // Two websites can use different files under one name.
        void known?.ready.then((remove) => remove()).catch(() => undefined);
      } catch {
        if (loaded.get(font.name) === entry) loaded.delete(font.name);
      }
    })
  );
}
/** `pack` has the files of the fonts that came with a theme. Until it is here, those fonts wait. */
export const loadSaved = (own: SiteFont[] | undefined, pack?: ThemePack) => {
  const items = pack?.fonts.items ?? {};
  return loadFonts(
    own?.filter((f) => f.files.every(({ id }) => !fontTheme(id) || items[id])),
    async (id) => (items[id] as unknown as Item) ?? api.getItem(fontLibrary, id)
  );
};

export type SavedFont = SiteFont & { vietnamese: boolean; origin: string };
/** Fonts that any website of this workspace already saved. */
export async function saved(name?: string): Promise<SavedFont[]> {
  const { data } = await api.listItems(fontLibrary, {
    fields: ['id', 'family', 'kind', 'weight', 'origin', 'vietnamese'],
    limit: 200,
    sort: ['-created_at'],
    filter: name ? { family: { _eq: name } } : { origin: { _eq: 'upload' } },
    totalCount: false
  });
  const fonts = new Map<string, SavedFont>();
  for (const row of data) {
    const key = String(row.family);
    const font: SavedFont = fonts.get(key) ?? {
      name: key,
      kind: row.kind as FontKind,
      files: [],
      vietnamese: row.vietnamese === true,
      origin: String(row.origin)
    };
    fonts.set(key, font);
    // The newest file wins when somebody saved a thickness twice.
    if (!font.files.some((f) => f.weight === row.weight) && font.files.length < 9)
      font.files.push({ id: String(row.id), weight: String(row.weight) });
  }
  return [...fonts.values()];
}
/** Save the files once. Another website that adds the same library font uses the same files. */
export async function store(font: NewFont, origin: 'library' | 'upload'): Promise<SiteFont> {
  const known = (await saved(font.name)).find((f) => f.origin === origin && origin === 'library');
  const files: FontFile[] = [];
  for (const { weight, parts } of font.files) {
    const same = known?.files.find((f) => f.weight === weight);
    if (same) {
      files.push(same);
      continue;
    }
    const item = await api.createItem(fontLibrary, {
      family: font.name,
      kind: font.kind,
      weight,
      origin,
      vietnamese: font.vietnamese,
      licence: font.licence,
      parts
    });
    files.push({ id: String(item.id), weight });
  }
  return { name: font.name, kind: font.kind, files };
}

export const maxFile = 1024 * 1024;
const signatures = ['774f4632', '774f4646', '00010000', '74727565', '4f54544f'];
const words: [RegExp, string][] = [
  [/variable|\bvf\b|wght/i, '100 900'],
  [/thin|hairline/i, '100'],
  [/(extra|ultra)[-_ ]?light/i, '200'],
  [/light/i, '300'],
  [/medium/i, '500'],
  [/(semi|demi)[-_ ]?bold/i, '600'],
  [/(extra|ultra)[-_ ]?bold/i, '800'],
  [/black|heavy/i, '900'],
  [/bold/i, '700']
];
/** The thickness that a file name such as "Brand-SemiBold.woff2" describes. */
export const weightFrom = (file: string) =>
  words.find(([word]) => word.test(file))?.[1] ?? file.match(/(?<!\d)([1-9]00)(?!\d)/)?.[1] ?? '400';
/** "BrandSans-SemiBold.woff2" becomes "Brand Sans". */
export const nameFrom = (file: string) =>
  file
    .replace(/\.\w+$/, '')
    .replace(/\[.*?\]/g, '')
    .replace(/([a-z])([A-Z])/g, '$1 $2')
    .replace(/[-_ ]*(variable ?font|variable|vf|wght|thin|hairline|extra|ultra|semi|demi|light|regular|normal|book|medium|bold|black|heavy|[1-9]00)\b/gi, ' ')
    .replace(/[^\p{L}\p{N} ]+/gu, ' ')
    .replace(/\s+/g, ' ')
    .trim()
    .slice(0, 40) || 'My font';
export type Upload = { file: string; weight: string; data: string };
export async function readFile(file: File): Promise<Upload> {
  if (/italic|oblique/i.test(file.name))
    throw Error(file.name + ' is a slanted style. Add the upright files, the page slants them itself.');
  if (file.size > maxFile) throw Error(file.name + ' is larger than 1 MB. WOFF2 files are the smallest.');
  const bytes = new Uint8Array(await file.arrayBuffer());
  const start = [...bytes.subarray(0, 4)].map((b) => b.toString(16).padStart(2, '0')).join('');
  if (!signatures.includes(start)) throw Error(file.name + ' is not a WOFF2, WOFF, TTF or OTF font.');
  return { file: file.name, weight: weightFrom(file.name), data: base64(bytes) };
}
const special = [...'ăơưđạảếộửữỳ'];
/**
 * Vietnamese letters that a font on this screen does not have. A letter the font lacks takes its width from
 * the next font in the list, so it changes when that font does.
 */
export function missingLetters(name: string) {
  const pen = document.createElement('canvas').getContext('2d');
  if (!pen) return [];
  const width = (letter: string, next: string) => {
    pen.font = "100px '" + name + "', " + next;
    return pen.measureText(letter).width;
  };
  return special.filter((c) => width(c, 'monospace') !== width(c, 'serif') || width(c, 'serif') !== width(c, 'sans-serif'));
}
