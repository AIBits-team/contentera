import { defaults, type Theme } from './catalog';
import { locate, rows } from './grid';
import { modern } from './look';
import { parseSite, type Site } from './site';
import type { Device } from './responsive';
import { localModel } from '../agent/local';
import type { ModelAdapter } from '../agent/runner';
export const themes: Record<string, Theme> = {
  Cedar: { ...defaults, paper: '#faf8ee' },
  Indigo: {
    ...defaults,
    accent: '#5046ce',
    ink: '#20204a',
    paper: '#f4f4ff',
    font: 'system-ui',
    radius: 20,
    shadow: 8
  },
  Vermilion: { ...defaults, accent: '#b83d21', ink: '#492318', paper: '#fff5ea', radius: 4, space: 32 },
  Midnight: {
    ...defaults,
    accent: '#b0c0ff',
    paper: '#111728',
    ink: '#eef2ff',
    font: 'system-ui',
    shadow: 12
  },
  Cobalt: { ...defaults, accent: '#1f3bd6', ink: '#10163a', font: 'Manrope', radius: 18 },
  Plum: { ...defaults, accent: '#7a2352', ink: '#2b1322', paper: '#fffafc', font: 'Fraunces', radius: 6 }
};
/** A palette changes colours, shapes and the main font. The owner's fonts and text styles stay. */
export function repaint(from: Theme | undefined, palette: Theme): Theme {
  const { look, fonts, text, mode, buttons } = from ?? {};
  return { ...palette, ...(look ? { look } : {}), ...(mode ? { mode } : {}), ...(buttons ? { buttons } : {}), ...(fonts ? { fonts } : {}), ...(text ? { text } : {}) };
}
export async function design(
  site: Site,
  prompt: string,
  scope: { page: string; index: number },
  target: string,
  device: Device,
  signal: AbortSignal,
  model: ModelAdapter = localModel
) {
  const next = parseSite(site),
    page = next.pages.find((p) => p.id === scope.page);
  if (!page?.blocks[scope.index] || !['Widget', 'Section', 'Page', 'Website'].includes(target))
    throw Error('Select a design target.');
  const group = rows(page.grids)[locate(page, scope.index).r];
  const response = await model.complete({
    signal,
    tools: [],
    system:
      'Return only a flat JSON design patch. Optional keys: palette (' +
      Object.keys(themes).join(', ') +
      '), align (left, center or right), padding (integer 0 to 160), size (heading px 10 to 112), width (percent 10 to 100). Only include requested changes. No markdown.',
    messages: [
      {
        role: 'user',
        text: JSON.stringify({
          request: prompt,
          target,
          device,
          kind: page.blocks[scope.index].kind,
          current: page.blocks[scope.index].responsive?.[device]
        })
      }
    ]
  });
  const raw = JSON.parse(
    (response.text ?? '')
      .trim()
      .replace(/^\x60{3}(json)?/i, '')
      .replace(/\x60{3}$/, '')
  );
  const { palette, align, padding, size, width } = raw;
  if (palette !== undefined && (typeof palette !== 'string' || !Object.hasOwn(themes, palette)))
    throw Error('Unknown palette.');
  const theme = themes[palette];
  if (target === 'Website' && theme) next.theme = repaint(site.theme, theme);
  for (const p of next.pages) {
    if (target !== 'Website' && p !== page) continue;
    p.blocks.forEach((b, i) => {
      if (target === 'Widget' && i !== scope.index) return;
      if (target === 'Section' && (i < group.start || i >= group.start + group.size)) return;
      const style = { ...b.responsive?.[device] };
      if (theme) {
        b.color = theme.paper;
        if (modern(site.theme) && target !== 'Website') b.settings = { ...b.settings, override: true };
        style.ink = theme.ink;
      }
      if (align !== undefined) style.align = align;
      if (size !== undefined) style.size = size;
      if (width !== undefined) style.width = width;
      if (padding !== undefined) style.padding = Array(4).fill(padding);
      b.responsive = { ...b.responsive, [device]: style };
    });
  }
  return parseSite(next);
}
