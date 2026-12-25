import { expect, it } from 'vitest';
import { blankFiles, canHave, editManifest, guide, hardToRead, idFrom, isText, newSection, nextVersion, showcase } from './themeauthor';
import { parseManifest, replaceable } from './themes';

it('makes an ID from any name', () => {
  expect(idFrom('Morning Loaf')).toBe('morning-loaf');
  expect(idFrom('Bánh mì Đà Nẵng')).toBe('banh-mi-da-nang');
  expect(idFrom('2026!')).toBe('theme');
  expect(idFrom('Loaf', ['loaf', 'loaf-2'])).toBe('loaf-3');
});
it('counts versions', () => {
  expect(nextVersion('1.0.3')).toBe('1.1.0');
  expect(nextVersion('1.9999.0')).toBe('2.0.0');
});
it('knows the files of a theme', () => {
  for (const path of ['theme.json', 'sections/Hero.astro', 'parts/deep/Plan.svelte', 'assets/logo.v2.svg', 'preview.png', 'LICENSE', 'README.md']) expect(canHave(path), path).toBe(true);
  for (const path of ['../a.js', '/etc/passwd', 'assets/../a.svg', 'assets/run.exe', 'astro.config.mjs', '.env', 'a b.js', '']) expect(canHave(path), path).toBe(false);
  expect([isText('assets/a.svg'), isText('LICENSE'), isText('assets/a.png')]).toEqual([true, true, false]);
});
it('starts themes that fit the rules', () => {
  const files = blankFiles('loaf', 'Loaf', 'Alan');
  const { entry, path } = newSection('BreadOfTheDay', 'Bread of the day');
  expect(path).toBe('sections/BreadOfTheDay.astro');
  const { sections } = JSON.parse(files['theme.json']);
  const manifest = parseManifest(JSON.parse(editManifest(files['theme.json'], { sections: { ...sections, BreadOfTheDay: entry }, description: undefined })));
  expect(Object.keys(manifest.sections)).toEqual(['Hero', 'BreadOfTheDay']);
  // One page has everything that the theme draws.
  const [page] = showcase(manifest).pages;
  expect(page.blocks).toHaveLength(2);
  expect(page.blocks[1].heading).toBe('Bread of the day');
  expect(page.grids).toHaveLength(2);
  expect(page.blocks.map((b) => b.nodeId)).toEqual(['sample-hero', 'sample-breadoftheday']);
  expect(showcase(manifest, 'BreadOfTheDay').pages[0].blocks[0].heading).toBe('Bread of the day');
  expect(showcase({ ...manifest, sections: {} }).pages[0].blocks.length).toBeGreaterThan(3);
});
it('finds colors that are hard to read, also in the dark version', () => {
  expect(hardToRead({ colors: { main: '#1f5f8b', paper: '#ffffff', text: '#111111' } })).toEqual([]);
  const found = hardToRead({ colors: { main: '#ffcc00', paper: '#ffffff', text: '#111111', dark: { main: '#88bbff', paper: '#101010', text: '#333333' } } });
  expect(found).toEqual(['main on paper has a contrast of 1.5, and needs 4.5', 'dark text on paper has a contrast of 1.5, and needs 4.5']);
});
it('tells authors about every widget they can draw', () => {
  for (const kind of replaceable) expect(guide).toContain(kind);
});
