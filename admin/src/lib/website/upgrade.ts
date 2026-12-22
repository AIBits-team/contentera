import { defaults } from './catalog';
import { row } from './grid';
import { LOOK } from './look';
import { parseSite, section as widget, type Block, type Site } from './site';

/** Move a website to the redesigned output. The caller previews the result before keeping it. */
export function upgrade(input: Site, name: string): Site {
  const site = parseSite(input);
  site.theme = { ...(site.theme ?? defaults), look: LOOK };
  // Older pages printed loose links. Shared navigation replaces them.
  if (!site.pages.some((p) => p.blocks.some((b) => ['Header', 'Menu', 'Footer'].includes(b.kind)))) {
    const label = name.trim() || site.pages[0].name;
    const shared = (kind: 'Header' | 'Footer'): Block => ({
      ...widget(kind, label),
      settings: { shared: 'site-' + kind.toLowerCase(), revision: 1 }
    });
    for (const p of site.pages) {
      if (p.grids.length > 38 || p.blocks.length > 118) continue;
      p.blocks = [shared('Header'), ...p.blocks, shared('Footer')];
      p.grids = [row([12], 1), ...p.grids, row([12], 1)];
    }
  }
  return parseSite(site);
}
