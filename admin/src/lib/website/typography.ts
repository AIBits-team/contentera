import { fontStack, type SiteFont } from './fontset';
export type Face = {
  bold?: boolean;
  italic?: boolean;
  underline?: boolean;
  font?: string;
  color?: string;
  href?: string;
};
export type Typography = Partial<Record<'heading' | 'text', Face>>;
export function parseType(data: unknown) {
  if (data === undefined) return;
  if (!data || typeof data !== 'object' || Array.isArray(data)) throw Error('Invalid typography.');
  const result: Typography = {};
  for (const key of ['heading', 'text'] as const) {
    const f = (data as Typography)[key];
    if (f === undefined) continue;
    if (!f || typeof f !== 'object' || Array.isArray(f)) throw Error('Invalid text style.');
    const face: Face = {};
    for (const k of ['bold', 'italic', 'underline'] as const) if (f[k] === true) face[k] = true;
    if (f.font !== undefined) {
      // parseSite checks that the website has this font.
      if (typeof f.font !== 'string' || !f.font || f.font.length > 40) throw Error('Unsupported font.');
      face.font = f.font;
    }
    if (f.color !== undefined) {
      if (typeof f.color !== 'string' || !/^#[a-f0-9]{6}$/i.test(f.color)) throw Error('Invalid color.');
      face.color = f.color;
    }
    if (f.href !== undefined) {
      if (
        typeof f.href !== 'string' ||
        f.href.length > 2048 ||
        !/^https:\/\//i.test(f.href) ||
        !URL.canParse(f.href)
      )
        throw Error('Enter an HTTPS link.');
      face.href = f.href;
    }
    if (Object.keys(face).length) result[key] = face;
  }
  return Object.keys(result).length ? result : undefined;
}
export function faceStyle(f?: Face, own?: SiteFont[]) {
  return f
    ? [
        f.bold ? 'font-weight:800' : '',
        f.italic ? 'font-style:italic' : '',
        f.underline || f.href ? 'text-decoration:underline' : '',
        f.font ? 'font-family:' + fontStack(f.font, false, own) : '',
        f.color ? 'color:' + f.color : ''
      ].join(';')
    : '';
}
