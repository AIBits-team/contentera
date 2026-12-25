import { contrast, legacy } from './catalog';
import { rows } from './grid';
import { shown } from './look';
import { preview } from './seo';
import { devices, type Device } from './responsive';
import { unreachable, type Site } from './site';

export type Finding = {
  type: 'Accessibility' | 'SEO' | 'Responsive';
  page: number;
  part: number;
  detail: string;
  device?: Device;
  target?: 'title' | 'map' | 'insert' | 'layout' | 'seo';
};
export function diagnose(site: Site) {
  const titleOf = (p: Site['pages'][number]) => preview(site, p).title.toLowerCase();
  const issues: Finding[] = [];
  const missing = unreachable(site);
  if (!site.seo?.url)
    issues.push({
      type: 'SEO',
      page: 0,
      part: 0,
      detail: 'Add your web address to turn on the sitemap, canonical links and social pictures.',
      target: 'seo'
    });
  site.pages.forEach((p, page) => {
    const add = (
      type: Finding['type'],
      detail: string,
      part = 0,
      device?: Device,
      target?: Finding['target']
    ) => issues.push({ type, page, part, detail, device, target });
    if (missing.includes(p))
      add('SEO', 'No link from Home reaches this page. Connect it in the map.', 0, undefined, 'map');
    if (site.pages.some((q) => q !== p && titleOf(q) === titleOf(p)))
      add('SEO', 'Another page uses this title. Choose a distinct page name.', 0, undefined, 'title');
    if (preview(site, p).title.length > 60)
      add('SEO', 'Consider a shorter page title for search results.', 0, undefined, 'title');
    if (!p.blocks.some((b) => b.kind === 'Entry list' || (legacy.includes(b.kind) && !['Image', 'Button'].includes(b.kind))))
      add('SEO', 'Add a Heading or Text widget for a main heading.', 0, undefined, 'insert');
    p.blocks.forEach((b, i) => {
      if (b.image && !b.settings?.alt?.trim())
        add(
          'Accessibility',
          'Check the media library description or add alternative text here if the image is informative.',
          i
        );
      if (['Video', 'YouTube', 'Vimeo'].includes(b.kind) && !b.settings?.url)
        add('Accessibility', 'Add a video address, or remove this empty player.', i);
      if (b.kind === 'Audio' && !b.settings?.url)
        add('Accessibility', 'Add an audio address, or remove this empty player.', i);
      if (b.kind === 'Map' && !b.settings?.place) add('Accessibility', 'Add a place, or remove this empty map.', i);
      if (b.kind === 'Entry list' && !b.settings?.of)
        add('Accessibility', 'Choose the content page whose entries this list shows.', i);
      if (b.kind === 'Button' && b.action === undefined && !b.buttons?.length)
        add('Accessibility', 'Choose a destination for this button.', i);
      for (const device of devices) {
        const style = b.responsive?.[device];
        const bg = site.theme && !b.settings?.override && b.color === '#ffffff' ? shown(site.theme).paper : b.color;
        if (style?.ink && contrast(style.ink, bg) < 4.5)
          add(
            'Accessibility',
            'Text contrast is below 4.5 to 1. Check the text and background colors.',
            i,
            device
          );
        if (style?.size && style.size < 14)
          add('Responsive', 'Text is smaller than 14 px. Consider increasing its size.', i, device);
      }
    });
    for (const { grid, group } of rows(p.grids)) {
      for (const device of ['Tablet', 'Phone'] as const) {
        const widths = grid[device];
        if (!widths) continue;
        const viewport = device === 'Phone' ? 390 : 720;
        const track = (viewport - 11 * grid.gap) / 12;
        widths.forEach((n, i) => {
          if (group[i].count && n * track + (n - 1) * grid.gap < 120)
            add(
              'Responsive',
              'This column may be narrower than 120 px. Widen it or stack the row.',
              group[i].start,
              device,
              'layout'
            );
        });
      }
    }
  });
  return issues;
}
