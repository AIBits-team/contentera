/** What a theme package may hold. Everything else is refused before any tool reads it. */
const most = { files: 200, file: 500000, all: 3000000 };
const fileName = /^(?:[A-Za-z0-9_-]+\/){0,6}[A-Za-z0-9_-]+\.(astro|svelte|css|js|ts|json)$/;
const sectionName = /^sections\/([A-Z][A-Za-z0-9]{0,40})\.astro$/;
/** The tools read files with these names by themselves. */
const settings = /(^|\/)(package|package-lock|tsconfig|jsconfig)\.json$/i;
export class ThemeError extends Error {}
/** The names of the theme's sections, in order. `files` are texts by their paths in the package. */
export function sectionsOf(files) {
  if (!files || typeof files !== 'object' || Array.isArray(files)) throw new ThemeError('The theme has no files.');
  const paths = Object.keys(files);
  if (paths.length > most.files) throw new ThemeError('A theme can have up to ' + most.files + ' files.');
  let all = 0;
  const seen = new Set();
  for (const path of paths) {
    const text = files[path];
    if (path.length > 200 || !fileName.test(path) || settings.test(path) || typeof text !== 'string')
      throw new ThemeError('A theme cannot have the file "' + path.slice(0, 200) + '".');
    // Two such files would be one file on some disks.
    if (seen.has(path.toLowerCase())) throw new ThemeError('Two files are called "' + path + '".');
    seen.add(path.toLowerCase());
    const bytes = Buffer.byteLength(text);
    all += bytes;
    if (bytes > most.file || all > most.all) throw new ThemeError('The file "' + path + '" makes the theme too large.');
    if (/sourceMappingURL/i.test(text)) throw new ThemeError('A theme cannot use a source map, as in "' + path + '".');
    checkSource(path, text);
    if (/import\s*\.\s*meta/.test(text)) throw new ThemeError('A theme cannot use import.meta, as in "' + path + '".');
  }
  const names = paths.map((p) => sectionName.exec(p)?.[1]).filter(Boolean).sort();
  if (!names.length) throw new ThemeError('The theme has no section. Add a file such as sections/Header.astro.');
  return names;
}
/** Styles as a browser reads them, so that no part can hide behind other spellings. */
const spelled = (css) =>
  css
    .replace(/\\([0-9a-f]{1,6})\s?/gi, (_, hex) => String.fromCodePoint(Math.min(parseInt(hex, 16), 0x10ffff)))
    .replace(/\\/g, '');
/**
 * Refuses styles that read other files. The tool that joins styles opens files by itself, without asking the
 * wall in compile.mjs, so nothing of that kind may reach it.
 */
function checkSource(path, text) {
  const at = path.endsWith('.css') ? 0 : /\.(astro|svelte)$/.test(path) ? text.search(/<style/i) : -1;
  if (at < 0) return;
  const css = spelled(text.slice(at));
  if (/@(import|config|plugin|source|reference|value)\b|\bcomposes\s*:/i.test(css) || /url\(\s*(?!["']?(data:|#))/i.test(css))
    throw new ThemeError('Styles cannot import other files, as in "' + path + '". Import a CSS file in the component instead.');
}
/** Refuses compiled styles that load anything from another address. The compiler removed their comments. */
export function checkStyles(css) {
  const plain = spelled(css).replace(/url\(\s*("data:[^"\n]*"|'data:[^'\n]*'|data:[^)\n]*)\s*\)/gi, '');
  if (/@import\b/i.test(plain) || /\/\/|https?:/i.test(plain.replace(/@namespace[^;]*;/gi, '')))
    throw new ThemeError('The styles of a theme cannot load files from other addresses.');
}
