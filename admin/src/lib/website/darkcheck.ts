import { contrast } from './catalog';
import { rows } from './grid';
import { band, modern, palette, versions } from './look';
import type { Block, Site } from './site';

/** Something with a color or a picture of its own, which does not change with the dark version. */
export type DarkPart = { page: number; part: number; kind: 'logo' | 'words' | 'ground'; color?: string; hard: boolean };
/** Colors that the owner chose for the words of an element. */
const inks = (b: Block) =>
  [...Object.values(b.responsive ?? {}).map((a) => a.ink), ...Object.values(b.typography ?? {}).map((f) => f.color)].filter((c) => c !== undefined);
/** What is worth a look before a dark version goes live. */
export function darkParts(site: Pick<Site, 'theme' | 'pages'>): DarkPart[] {
  const dark = site.theme && versions(site.theme).find((v) => v.dark);
  if (!dark || !modern(site.theme)) return [];
  const found: DarkPart[] = [];
  site.pages.forEach(({ grids, blocks }, page) => {
    for (const { grid, siblings, start, size } of rows(grids)) {
      if (siblings !== grids) continue;
      const style = band(grid, blocks.slice(start, start + size));
      const own = style.tone === 'custom' && !style.image;
      if (own && size) found.push({ page, part: start, kind: 'ground', color: style.color, hard: false });
      const { grounds } = palette(dark.theme, style, true);
      blocks.slice(start, start + size).forEach((b, i) => {
        const part = start + i;
        if (b.kind === 'Logo' && b.image && !b.settings?.darkImage) found.push({ page, part, kind: 'logo', hard: true });
        const mine = !!b.settings?.override;
        if (mine) found.push({ page, part, kind: 'ground', color: b.color, hard: false });
        // These grounds are the same in both versions, so the words were fine or not before.
        if (mine || own || style.image || (b.kind === 'Hero' && b.settings?.variant === 'cover')) return;
        const color = inks(b).find((c) => grounds.some((g) => contrast(g, c) < 4.5));
        if (color) found.push({ page, part, kind: 'words', color, hard: true });
      });
    }
  });
  return found.sort((a, b) => Number(b.hard) - Number(a.hard));
}
/** The element without colors for its words, so that they follow the theme in both versions. */
export function followTheme(input: Site, { page, part }: DarkPart): Site {
  const site: Site = JSON.parse(JSON.stringify(input));
  const block = site.pages[page].blocks[part];
  for (const look of Object.values(block.responsive ?? {})) delete look.ink;
  for (const face of Object.values(block.typography ?? {})) delete face.color;
  return site;
}
